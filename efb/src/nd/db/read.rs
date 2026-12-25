// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Joe Pearson
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::collections::HashMap;

use geo::{Coord, LineString, Point, Polygon};
use rusqlite::{params, Connection};

use crate::core::MagneticVariation;
use crate::error::{Error, Result};
use crate::measurements::{Angle, Length};
use crate::nd::{
    AiracCycle, Airport, Airspace, AirspaceClassification, AirspaceType, Contact,
    LocationIndicator, NavigationData, NavigationDataBuilder, Region, Runway, RunwaySurface,
    SourceFormat, TerritoryLetters, Waypoint, WaypointUsage,
};

use super::encoding::vd_from_row;

pub(super) fn all_partitions(conn: &mut Connection) -> Result<Vec<NavigationData>> {
    let partitions = select_partitions(conn)?;

    let mut out = Vec::with_capacity(partitions.len());
    for (partition_id_str, source_format) in partitions {
        let partition_id: u64 =
            partition_id_str
                .parse()
                .map_err(|e: std::num::ParseIntError| {
                    Error::Database(format!("invalid partition id {:?}: {e}", partition_id_str))
                })?;

        let mut builder = NavigationDataBuilder::new()
            .with_format(source_format)
            .with_partition_id(partition_id);

        load_airports(conn, &partition_id_str, &mut builder)?;
        load_waypoints(conn, &partition_id_str, &mut builder)?;
        load_airspaces(conn, &partition_id_str, &mut builder)?;
        load_errors(conn, &partition_id_str, &mut builder)?;

        let builder = load_metadata(conn, &partition_id_str, builder)?;

        out.push(builder.build());
    }

    Ok(out)
}

fn select_partitions(conn: &Connection) -> Result<Vec<(String, SourceFormat)>> {
    let mut stmt = conn.prepare("SELECT id, source_format FROM partitions")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, SourceFormat>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Loads the metadata, whose cycle takes the place of the navaids' cycle.
fn load_metadata(
    conn: &Connection,
    partition_id: &str,
    mut builder: NavigationDataBuilder,
) -> Result<NavigationDataBuilder> {
    let (cycle, remarks, contact): (Option<AiracCycle>, String, Option<String>) = conn.query_row(
        "SELECT airac_cycle, remarks, contact FROM partitions WHERE id = ?1",
        params![partition_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;

    let remarks: Vec<String> = serde_json::from_str(&remarks)
        .map_err(|e| Error::Database(format!("invalid remarks {remarks:?}: {e}")))?;
    for remark in remarks {
        builder.add_remark(remark);
    }

    let contact: Option<Contact> = contact
        .map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| Error::Database(format!("invalid contact {json:?}: {e}")))
        })
        .transpose()?;

    Ok(builder.with_cycle(cycle).with_contact(contact))
}

/// Loads the errors that were collected when the partition was read.
fn load_errors(
    conn: &Connection,
    partition_id: &str,
    builder: &mut NavigationDataBuilder,
) -> Result<()> {
    let mut stmt =
        conn.prepare("SELECT json(error) FROM errors WHERE partition_id = ?1 ORDER BY id")?;

    let mut rows = stmt.query(params![partition_id])?;
    while let Some(row) = rows.next()? {
        let json: String = row.get(0)?;
        let error: Error = serde_json::from_str(&json)
            .map_err(|e| Error::Database(format!("invalid error {json:?}: {e}")))?;
        builder.add_error(error);
    }

    Ok(())
}

fn load_airports(
    conn: &Connection,
    partition_id: &str,
    builder: &mut NavigationDataBuilder,
) -> Result<()> {
    let runways_by_airport = load_runways_by_airport(conn, partition_id)?;

    let mut stmt = conn.prepare(
        "SELECT id, icao_ident, iata_designator, name, lat, lon, \
                mag_var_degrees, elevation_kind, elevation_value, airac_cycle \
         FROM airports WHERE partition_id = ?1",
    )?;

    let mut rows = stmt.query(params![partition_id])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let icao_ident: LocationIndicator = row.get(1)?;
        let iata_designator: String = row.get(2)?;
        let name: String = row.get(3)?;
        let lat: f64 = row.get(4)?;
        let lon: f64 = row.get(5)?;
        let mag_var: Option<MagneticVariation> = row.get(6)?;
        let elevation_kind: String = row.get(7)?;
        let elevation_value: Option<i64> = row.get(8)?;
        let cycle: Option<AiracCycle> = row.get(9)?;

        let elevation = vd_from_row(&elevation_kind, elevation_value).ok_or_else(|| {
            Error::Database(format!(
                "airport {icao_ident:?} has invalid elevation kind {elevation_kind:?}"
            ))
        })?;

        let runways = runways_by_airport.get(&id).cloned().unwrap_or_default();

        builder.add_airport(Airport {
            icao_ident,
            iata_designator,
            name,
            coordinate: Point::new(lon, lat),
            mag_var,
            elevation,
            runways,
            cycle,
        });
    }

    Ok(())
}

/// Loads every runway for the partition in one query and groups them by
/// `airport_id`. Avoids the N+1 query pattern of reading runways per airport.
fn load_runways_by_airport(
    conn: &Connection,
    partition_id: &str,
) -> Result<HashMap<i64, Vec<Runway>>> {
    let mut stmt = conn.prepare(
        "SELECT r.airport_id, r.designator, r.bearing_degrees, r.length_meters, \
                r.tora_meters, r.toda_meters, r.lda_meters, r.displaced_threshold_meters, \
                r.surface, r.slope_percent, r.elev_kind, r.elev_value \
         FROM runways r \
         JOIN airports a ON a.id = r.airport_id \
         WHERE a.partition_id = ?1",
    )?;

    let mut rows = stmt.query(params![partition_id])?;
    let mut by_airport: HashMap<i64, Vec<Runway>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let airport_id: i64 = row.get(0)?;
        let designator: String = row.get(1)?;
        let bearing_degrees: f64 = row.get(2)?;
        let length_meters: f64 = row.get(3)?;
        let tora_meters: Option<f64> = row.get(4)?;
        let toda_meters: Option<f64> = row.get(5)?;
        let lda_meters: Option<f64> = row.get(6)?;
        let displaced_threshold_meters: Option<f64> = row.get(7)?;
        let surface: Option<RunwaySurface> = row.get(8)?;
        let slope_percent: Option<f64> = row.get(9)?;
        let elev_kind: String = row.get(10)?;
        let elev_value: Option<i64> = row.get(11)?;

        let elev = vd_from_row(&elev_kind, elev_value).ok_or_else(|| {
            Error::Database(format!(
                "runway {designator:?} has invalid elev kind {elev_kind:?}"
            ))
        })?;

        by_airport.entry(airport_id).or_default().push(Runway {
            designator,
            bearing: Angle::t(bearing_degrees as f32),
            length: Length::m(length_meters as f32),
            tora: tora_meters.map(|m| Length::m(m as f32)),
            toda: toda_meters.map(|m| Length::m(m as f32)),
            lda: lda_meters.map(|m| Length::m(m as f32)),
            displaced_threshold: displaced_threshold_meters.map(|m| Length::m(m as f32)),
            surface,
            slope: slope_percent.map(|slope| slope as f32),
            elev,
        });
    }
    Ok(by_airport)
}

fn load_waypoints(
    conn: &Connection,
    partition_id: &str,
    builder: &mut NavigationDataBuilder,
) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT fix_ident, description, usage, lat, lon, \
                mag_var_degrees, terminal_airport_ident, \
                territory, airac_cycle \
         FROM waypoints WHERE partition_id = ?1",
    )?;

    let mut rows = stmt.query(params![partition_id])?;
    while let Some(row) = rows.next()? {
        let fix_ident: String = row.get(0)?;
        let desc: String = row.get(1)?;
        let usage: WaypointUsage = row.get(2)?;
        let lat: f64 = row.get(3)?;
        let lon: f64 = row.get(4)?;
        let mag_var: Option<MagneticVariation> = row.get(5)?;
        let region: Region = row.get(6)?;
        let territory: Option<TerritoryLetters> = row.get(7)?;
        let cycle: Option<AiracCycle> = row.get(8)?;
        builder.add_waypoint(Waypoint {
            fix_ident,
            desc,
            usage,
            coordinate: Point::new(lon, lat),
            mag_var,
            region,
            territory,
            cycle,
        });
    }

    Ok(())
}

fn load_airspaces(
    conn: &Connection,
    partition_id: &str,
    builder: &mut NavigationDataBuilder,
) -> Result<()> {
    let mut rings_by_airspace = load_airspace_vertices(conn, partition_id)?;

    let mut stmt = conn.prepare(
        "SELECT id, name, airspace_type, classification, \
                ceiling_kind, ceiling_value, floor_kind, floor_value, activity \
         FROM airspaces WHERE partition_id = ?1",
    )?;

    let mut rows = stmt.query(params![partition_id])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let name: String = row.get(1)?;
        let airspace_type = match row.get(2)? {
            AirspaceType::Alert { .. } => AirspaceType::Alert {
                activity: row.get(8)?,
            },
            airspace_type => airspace_type,
        };
        let classification: Option<AirspaceClassification> = row.get(3)?;
        let ceiling_kind: String = row.get(4)?;
        let ceiling_value: Option<i64> = row.get(5)?;
        let floor_kind: String = row.get(6)?;
        let floor_value: Option<i64> = row.get(7)?;

        let ceiling = vd_from_row(&ceiling_kind, ceiling_value).ok_or_else(|| {
            Error::Database(format!(
                "airspace {name:?} has invalid ceiling kind {ceiling_kind:?}"
            ))
        })?;
        let floor = vd_from_row(&floor_kind, floor_value).ok_or_else(|| {
            Error::Database(format!(
                "airspace {name:?} has invalid floor kind {floor_kind:?}"
            ))
        })?;
        let rings = rings_by_airspace.remove(&id).unwrap_or_default();
        let polygon = polygon_from_rings(id, rings)?;

        builder.add_airspace(Airspace {
            name,
            airspace_type,
            classification,
            ceiling,
            floor,
            polygon,
        });
    }

    Ok(())
}

/// Loads every airspace vertex for the partition in one query and groups them
/// by `(airspace_id, ring)` in a single pass. Avoids the per-airspace query.
fn load_airspace_vertices(
    conn: &Connection,
    partition_id: &str,
) -> Result<HashMap<i64, Vec<Vec<Coord<f64>>>>> {
    let mut stmt = conn.prepare(
        "SELECT v.airspace_id, v.ring, v.lat, v.lon \
         FROM airspace_vertices v \
         JOIN airspaces a ON a.id = v.airspace_id \
         WHERE a.partition_id = ?1 \
         ORDER BY v.airspace_id, v.ring, v.ordinal",
    )?;

    let mut rows = stmt.query(params![partition_id])?;
    let mut by_airspace: HashMap<i64, Vec<Vec<Coord<f64>>>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let airspace_id: i64 = row.get(0)?;
        let ring: i64 = row.get(1)?;
        let lat: f64 = row.get(2)?;
        let lon: f64 = row.get(3)?;

        let rings = by_airspace.entry(airspace_id).or_default();
        let idx = ring as usize;
        if rings.len() <= idx {
            rings.resize_with(idx + 1, Vec::new);
        }
        rings[idx].push(Coord { x: lon, y: lat });
    }
    Ok(by_airspace)
}

fn polygon_from_rings(airspace_id: i64, rings: Vec<Vec<Coord<f64>>>) -> Result<Polygon<f64>> {
    let mut rings = rings.into_iter();
    let exterior = rings
        .next()
        .map(LineString::from)
        .ok_or_else(|| Error::Database(format!("airspace {airspace_id} has no exterior ring")))?;
    let interiors: Vec<LineString<f64>> = rings.map(LineString::from).collect();
    Ok(Polygon::new(exterior, interiors))
}
