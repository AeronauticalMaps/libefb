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

use log::{debug, info, trace, warn};
use ofmx::{
    CodeCompositionSfc, CodeDatum, CodeDayPeriod, CodeTypeDeclDistRwy, CodeTypeDesigPt, RdnUid,
    RwyUid, UomDistHorz, UomElev,
};

use crate::error::Error;
use crate::measurements::{Angle, Length, LengthUnit};
use crate::nd::{
    AiracCycle, Airport, LocationIndicator, NavigationData, Region, Runway, RunwaySurface,
    SourceFormat, Waypoint, WaypointUsage,
};
use crate::VerticalDistance;

impl NavigationData {
    /// Creates navigation data from an OFMX snapshot of open flightmaps.
    ///
    /// The AIRAC cycle is the one effective on the snapshot's effective
    /// date. Aerodromes become airports with their ICAO location indicator
    /// (`codeIcao`) as ident, e.g. EKRK, and runway directions become the
    /// runways of their airport.
    /// Designated points become waypoints with their code as ident, and
    /// the points associated with an aerodrome become terminal waypoints
    /// of that aerodrome, e.g. TUBORG in the terminal area of EKCH.
    ///
    /// Aerodromes without an ICAO location indicator are skipped with
    /// their runways and points.
    ///
    /// # Errors
    ///
    /// Returns an error if the snapshot can't be read. Invalid records and
    /// positions in another datum than WGS 84 don't fail the navigation
    /// data but are listed in its errors.
    pub fn try_from_ofmx(data: &[u8]) -> Result<Self, Error> {
        info!("loading navigation data from OFMX ({} bytes)", data.len());

        let snapshot = ofmx::read_snapshot(data).map_err(|e| Error::InvalidOfmx(e.to_string()))?;

        let cycle = AiracCycle::from(snapshot.effective_date());
        debug!("{} effective in AIRAC cycle {}", snapshot.version(), cycle);

        // the code of an aerodrome (`codeId`) is its ICAO location
        // indicator, IATA code or a generated code (`codeIdAdHp`), so the
        // ICAO location indicator is looked up by the code
        let aerodromes: HashMap<&str, Option<&str>> = snapshot
            .airport_heliports()
            .iter()
            .filter_map(|ahp| Some((ahp.ahp_uid.code_id.as_deref()?, ahp.code_icao.as_deref())))
            .collect();

        let runways_by_uid: HashMap<&RwyUid, &ofmx::Runway> = snapshot
            .runways()
            .iter()
            .map(|rwy| (&rwy.rwy_uid, rwy))
            .collect();

        let mut declared_distances: HashMap<&RdnUid, Vec<&ofmx::RunwayDeclaredDistance>> =
            HashMap::new();
        for declared in snapshot.runway_declared_distances() {
            // a runway has one set of declared distances, so we take
            // those by day and leave those by night aside
            if matches!(
                declared.rdd_uid.code_day_period,
                None | Some(CodeDayPeriod::A | CodeDayPeriod::D)
            ) {
                declared_distances
                    .entry(&declared.rdd_uid.rdn_uid)
                    .or_default()
                    .push(declared);
            }
        }

        let mut builder = NavigationData::builder();
        let mut airports = 0u32;
        let mut runways = 0u32;
        let mut waypoints = 0u32;

        for error in snapshot.errors() {
            warn!("skip record: {}", error);
            builder.add_error(Error::InvalidOfmx(error.to_string()));
        }

        for ahp in snapshot.airport_heliports() {
            match airport(ahp, cycle) {
                Ok(Some(arpt)) => {
                    trace!("loaded airport {}", arpt.icao_ident);
                    builder.add_airport(arpt);
                    airports += 1;
                }
                Ok(None) => warn!(
                    "skip aerodrome {:?} without ICAO location indicator",
                    ahp.ahp_uid.code_id
                ),
                Err(e) => {
                    warn!("skip record: {}", e);
                    builder.add_error(e);
                }
            }
        }

        for direction in snapshot.runway_directions() {
            let distances = declared_distances
                .get(&direction.rdn_uid)
                .map(Vec::as_slice)
                .unwrap_or_default();

            let result = match runways_by_uid.get(&direction.rdn_uid.rwy_uid) {
                Some(rwy) => runway(direction, rwy, distances, &aerodromes),
                None => Err(Error::InvalidOfmx(format!(
                    "runway direction {:?} uses unknown runway {:?}",
                    direction.rdn_uid.txt_desig, direction.rdn_uid.rwy_uid.txt_desig
                ))),
            };

            match result {
                Ok(Some((airport, rwy))) => {
                    trace!("loaded runway {} at {}", rwy.designator, airport);
                    builder.add_runway(airport.to_string(), rwy);
                    runways += 1;
                }
                Ok(None) => warn!(
                    "skip runway {:?} of aerodrome {:?} without ICAO location indicator",
                    direction.rdn_uid.txt_desig, direction.rdn_uid.rwy_uid.ahp_uid.code_id
                ),
                Err(e) => {
                    warn!("skip record: {}", e);
                    builder.add_error(e);
                }
            }
        }

        for point in snapshot.designated_points() {
            match waypoint(point, &aerodromes, cycle) {
                Ok(Some(wp)) => {
                    trace!("loaded waypoint {}", wp.fix_ident);
                    builder.add_waypoint(wp);
                    waypoints += 1;
                }
                Ok(None) => warn!(
                    "skip point {:?} of aerodrome without ICAO location indicator",
                    point.dpn_uid.code_id
                ),
                Err(e) => {
                    warn!("skip record: {}", e);
                    builder.add_error(e);
                }
            }
        }

        let nd = builder
            .with_source(data)
            .with_format(SourceFormat::Ofmx)
            .build();

        debug!(
            "OFMX loading complete: {} airports, {} runways, {} waypoints",
            airports, runways, waypoints
        );

        if !nd.errors().is_empty() {
            warn!("OFMX loading produced {} error(s)", nd.errors().len());
        }

        Ok(nd)
    }
}

/// Converts an aerodrome to an airport. Returns `None` for an aerodrome
/// without ICAO location indicator.
fn airport(ahp: &ofmx::AirportHeliport, cycle: AiracCycle) -> Result<Option<Airport>, Error> {
    let Some(icao_ident) = ahp.code_icao.as_deref() else {
        return Ok(None);
    };
    let icao_ident = LocationIndicator::new(icao_ident)?;

    let (Some(lat), Some(long)) = (ahp.geo_lat, ahp.geo_long) else {
        return Err(Error::InvalidOfmx(format!(
            "aerodrome {icao_ident} has no reference point"
        )));
    };

    // TODO: Transform the position to WGS 84 instead of rejecting it.
    if ahp.code_datum != Some(CodeDatum::WGE) {
        return Err(Error::InvalidOfmx(format!(
            "aerodrome {icao_ident} is not in WGS 84 but in {}",
            ahp.code_datum.as_ref().map_or("-", CodeDatum::as_str)
        )));
    }

    let elevation = match ahp.val_elev {
        Some(elev) => msl(elev, ahp.uom_dist_ver.as_ref())?,
        None => VerticalDistance::Gnd,
    };

    Ok(Some(Airport {
        icao_ident,
        iata_designator: ahp.code_iata.clone().unwrap_or_default(),
        name: ahp.txt_name.clone().unwrap_or_default(),
        coordinate: geo::Point::new(long, lat),
        mag_var: ahp.val_mag_var.map(|degrees| (degrees as f32).into()),
        elevation,
        runways: Vec::new(),
        cycle: Some(cycle),
    }))
}

/// Converts an elevation in feet or metres to a distance above mean sea
/// level in feet.
fn msl(value: f64, uom: Option<&UomElev>) -> Result<VerticalDistance, Error> {
    let elevation = match uom {
        Some(UomElev::FT) => Length::ft(value as f32),
        Some(UomElev::M) => Length::m(value as f32),
        uom => {
            return Err(Error::InvalidOfmx(format!(
                "unsupported elevation unit {}",
                uom.map_or("-", UomElev::as_str)
            )))
        }
    };

    let ft = *elevation.convert_to(LengthUnit::Feet).value();

    u16::try_from(ft.round() as i64)
        .map(VerticalDistance::Msl)
        .map_err(|_| Error::InvalidOfmx(format!("elevation {ft} ft is out of range")))
}

fn length(value: f64, uom: Option<&UomDistHorz>) -> Result<Length, Error> {
    let value = value as f32;

    match uom {
        Some(UomDistHorz::M) => Ok(Length::m(value)),
        Some(UomDistHorz::FT) => Ok(Length::ft(value)),
        Some(UomDistHorz::KM) => Ok(Length::km(value)),
        Some(UomDistHorz::NM) => Ok(Length::nm(value)),
        uom => Err(Error::InvalidOfmx(format!(
            "unsupported length unit {}",
            uom.map_or("-", UomDistHorz::as_str)
        ))),
    }
}

/// Returns the ICAO location indicator of the aerodrome with the UID, or
/// `None` if the aerodrome has none.
fn icao_ident<'a>(
    ahp_uid: &ofmx::AhpUid,
    aerodromes: &HashMap<&str, Option<&'a str>>,
) -> Result<Option<&'a str>, Error> {
    let code_id = ahp_uid.code_id.as_deref().unwrap_or_default();

    aerodromes
        .get(code_id)
        .copied()
        .ok_or_else(|| Error::InvalidOfmx(format!("unknown aerodrome {code_id:?}")))
}

/// Converts a runway direction with its declared distances to a runway
/// of its airport. Returns `None` for a runway of an aerodrome without
/// ICAO location indicator.
fn runway<'a>(
    direction: &ofmx::RunwayDirection,
    rwy: &ofmx::Runway,
    distances: &[&ofmx::RunwayDeclaredDistance],
    aerodromes: &HashMap<&str, Option<&'a str>>,
) -> Result<Option<(&'a str, Runway)>, Error> {
    let Some(airport) = icao_ident(&direction.rdn_uid.rwy_uid.ahp_uid, aerodromes)? else {
        return Ok(None);
    };

    let designator = direction.rdn_uid.txt_desig.as_deref().ok_or_else(|| {
        Error::InvalidOfmx(format!("runway direction at {airport} has no designator"))
    })?;

    let bearing = direction.val_mag_brg.ok_or_else(|| {
        Error::InvalidOfmx(format!(
            "runway {designator} at {airport} has no magnetic bearing"
        ))
    })?;

    let len = rwy.val_len.ok_or_else(|| {
        Error::InvalidOfmx(format!("runway {designator} at {airport} has no length"))
    })?;

    Ok(Some((
        airport,
        Runway {
            designator: designator.to_string(),
            bearing: Angle::m(bearing as f32),
            length: length(len, rwy.uom_dim_rwy.as_ref())?,
            tora: declared(distances, CodeTypeDeclDistRwy::TORA)?,
            toda: declared(distances, CodeTypeDeclDistRwy::TODA)?,
            lda: declared(distances, CodeTypeDeclDistRwy::LDA)?,
            displaced_threshold: declared(distances, CodeTypeDeclDistRwy::DPLM)?,
            surface: match rwy.code_composition {
                Some(CodeCompositionSfc::ASPH | CodeCompositionSfc::CONC_ASPH) => {
                    Some(RunwaySurface::Asphalt)
                }
                Some(CodeCompositionSfc::CONC) => Some(RunwaySurface::Concrete),
                Some(CodeCompositionSfc::GRASS) => Some(RunwaySurface::Grass),
                _ => None,
            },
            slope: None,
            elev: VerticalDistance::Gnd,
        },
    )))
}

/// Returns the declared distance of `kind`, e.g. TORA, among `distances`.
fn declared(
    distances: &[&ofmx::RunwayDeclaredDistance],
    kind: CodeTypeDeclDistRwy,
) -> Result<Option<Length>, Error> {
    distances
        .iter()
        .find(|declared| declared.rdd_uid.code_type.as_ref() == Some(&kind))
        .and_then(|declared| Some((declared.val_dist?, declared.uom_dist.as_ref())))
        .map(|(value, uom)| length(value, uom))
        .transpose()
}

/// Converts a designated point to a waypoint. Returns `None` for a point
/// of an aerodrome without ICAO location indicator.
fn waypoint(
    point: &ofmx::DesignatedPoint,
    aerodromes: &HashMap<&str, Option<&str>>,
    cycle: AiracCycle,
) -> Result<Option<Waypoint>, Error> {
    let code_id = point
        .dpn_uid
        .code_id
        .as_deref()
        .ok_or_else(|| Error::InvalidOfmx("designated point has no codeId".to_string()))?;

    let (Some(lat), Some(long)) = (point.dpn_uid.geo_lat, point.dpn_uid.geo_long) else {
        return Err(Error::InvalidOfmx(format!(
            "designated point {code_id} has no position"
        )));
    };

    // TODO: Transform the position to WGS 84 instead of rejecting it.
    if point.code_datum != Some(CodeDatum::WGE) {
        return Err(Error::InvalidOfmx(format!(
            "designated point {code_id} is not in WGS 84 but in {}",
            point.code_datum.as_ref().map_or("-", CodeDatum::as_str)
        )));
    }

    let is_vfr = matches!(
        point.code_type,
        Some(
            CodeTypeDesigPt::VFR_RP
                | CodeTypeDesigPt::VFR_MRP
                | CodeTypeDesigPt::VFR_ENR
                | CodeTypeDesigPt::VFR_GLDR
                | CodeTypeDesigPt::VFR_HELI
        )
    );

    let region = match &point.ahp_uid_assoc {
        Some(ahp_uid) => match icao_ident(ahp_uid, aerodromes)? {
            Some(airport) => Region::TerminalArea(
                LocationIndicator::new(airport)?
                    .as_str()
                    .as_bytes()
                    .try_into()
                    .expect("location indicator should have four letters"),
            ),
            None => return Ok(None),
        },
        None => Region::Enroute,
    };

    Ok(Some(Waypoint {
        fix_ident: code_id.to_string(),
        desc: point.txt_name.as_deref().unwrap_or(code_id).to_string(),
        usage: if is_vfr {
            WaypointUsage::VFROnly
        } else {
            WaypointUsage::Unknown
        },
        coordinate: geo::Point::new(long, lat),
        mag_var: None,
        region,
        territory: None,
        cycle: Some(cycle),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nd::{Fix, NavAid};

    // EKCH, EKRK with runway 29 and EKBJE1 of the open flightmaps data
    // of Denmark, shortened to the elements read
    const EKCH: &str = r#"
        <Ahp>
            <AhpUid mid="07f5b2bc-3843-9eff-1f9d-1b43a20d68d0" region="EKDK">
                <codeId>EKCH</codeId>
            </AhpUid>
            <txtName>KØBENHAVN/KASTRUP</txtName>
            <codeIcao>EKCH</codeIcao>
            <codeIata>CPH</codeIata>
            <codeType>AD</codeType>
            <geoLat>55.61791667N</geoLat>
            <geoLong>012.65597222E</geoLong>
            <codeDatum>WGE</codeDatum>
            <valElev>17</valElev>
            <uomDistVer>FT</uomDistVer>
            <valMagVar>2.5</valMagVar>
        </Ahp>"#;

    const EKRK: &str = r#"
        <Ahp>
            <AhpUid mid="835dd948-53ee-3c12-f5fe-97e04b98abb0" region="EKDK">
                <codeId>EKRK</codeId>
            </AhpUid>
            <txtName>KØBENHAVN/ROSKILDE</txtName>
            <codeIcao>EKRK</codeIcao>
            <codeIata>RKE</codeIata>
            <codeType>AD</codeType>
            <geoLat>55.58556667N</geoLat>
            <geoLong>012.13142778E</geoLong>
            <codeDatum>WGE</codeDatum>
            <valElev>146</valElev>
            <uomDistVer>FT</uomDistVer>
            <valMagVar>4</valMagVar>
        </Ahp>"#;

    const EKRK_RWY_11_29: &str = r#"
        <Rwy>
            <RwyUid mid="0b2e3774-36ef-35e9-5e83-ee01f023cbed">
                <AhpUid mid="835dd948-53ee-3c12-f5fe-97e04b98abb0" region="EKDK">
                    <codeId>EKRK</codeId>
                </AhpUid>
                <txtDesig>11/29</txtDesig>
            </RwyUid>
            <valLen>1799</valLen>
            <valWid>31</valWid>
            <uomDimRwy>M</uomDimRwy>
            <codeComposition>ASPH</codeComposition>
        </Rwy>
        <Rdn>
            <RdnUid mid="bb6748fd-dbf9-12a4-f3e0-c57569af7c8e">
                <RwyUid mid="0b2e3774-36ef-35e9-5e83-ee01f023cbed">
                    <AhpUid mid="835dd948-53ee-3c12-f5fe-97e04b98abb0" region="EKDK">
                        <codeId>EKRK</codeId>
                    </AhpUid>
                    <txtDesig>11/29</txtDesig>
                </RwyUid>
                <txtDesig>29</txtDesig>
            </RdnUid>
            <geoLat>55.58306389N</geoLat>
            <geoLong>012.14038611E</geoLong>
            <valTrueBrg>296</valTrueBrg>
            <valMagBrg>292</valMagBrg>
        </Rdn>"#;

    fn ekrk_rdd_29(code_type: &str, val_dist: u32) -> String {
        format!(
            r#"<Rdd>
                <RddUid>
                    <RdnUid mid="bb6748fd-dbf9-12a4-f3e0-c57569af7c8e">
                        <RwyUid mid="0b2e3774-36ef-35e9-5e83-ee01f023cbed">
                            <AhpUid mid="835dd948-53ee-3c12-f5fe-97e04b98abb0" region="EKDK">
                                <codeId>EKRK</codeId>
                            </AhpUid>
                            <txtDesig>11/29</txtDesig>
                        </RwyUid>
                        <txtDesig>29</txtDesig>
                    </RdnUid>
                    <codeType>{code_type}</codeType>
                    <codeDayPeriod>A</codeDayPeriod>
                </RddUid>
                <valDist>{val_dist}</valDist>
                <uomDist>M</uomDist>
            </Rdd>"#
        )
    }

    const EKBJE1: &str = r#"
        <Ahp>
            <AhpUid mid="c83f075c-7ed6-e2f8-acef-d07787b55d4a" region="EKDK">
                <codeId>EKBJE1</codeId>
            </AhpUid>
            <txtName>BJERGBY FLYVEPLA</txtName>
            <codeType>UL</codeType>
            <geoLat>57.50138333N</geoLat>
            <geoLong>010.05638333E</geoLong>
            <codeDatum>WGE</codeDatum>
            <valElev>45.0</valElev>
            <uomDistVer>M</uomDistVer>
        </Ahp>"#;

    fn designated_point(code_id: &str, code_type: &str, airport: Option<&str>) -> String {
        let ahp_uid_assoc = airport
            .map(|airport| {
                format!(r#"<AhpUidAssoc region="EKDK"><codeId>{airport}</codeId></AhpUidAssoc>"#)
            })
            .unwrap_or_default();

        format!(
            r#"<Dpn>
                <DpnUid mid="61c46edc-4be3-102a-9deb-4e1560ffec6f" region="EKDK">
                    <codeId>{code_id}</codeId>
                    <geoLat>55.71527778N</geoLat>
                    <geoLong>012.59888889E</geoLong>
                </DpnUid>
                {ahp_uid_assoc}
                <codeDatum>WGE</codeDatum>
                <codeType>{code_type}</codeType>
                <txtName>{code_id}</txtName>
            </Dpn>"#
        )
    }

    fn navigation_data() -> NavigationData {
        let members = [
            EKCH.to_string(),
            EKRK.to_string(),
            EKRK_RWY_11_29.to_string(),
            ekrk_rdd_29("TORA", 1799),
            ekrk_rdd_29("LDA", 1740),
            ekrk_rdd_29("DPLM", 59),
            EKBJE1.to_string(),
            designated_point("TUBORG", "VFR-MRP", Some("EKCH")),
            designated_point("BIRKA", "ICAO", None),
            designated_point("BJERRE", "VFR-RP", Some("EKBJE1")),
        ]
        .concat();

        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <OFMX-Snapshot version="0.1" effective="2026-11-22T19:44:36Z"
                origin="ofmx editor latest" created="2026-11-22T19:44:36Z"
                namespace="210444d1-4576-e92d-0983-4669182a8c04">
                {members}
            </OFMX-Snapshot>"#
        );

        NavigationData::try_from_ofmx(xml.as_bytes()).expect("OFMX should be readable")
    }

    #[test]
    fn loads_vfr_points_of_aerodrome_as_terminal_waypoints() {
        let nd = navigation_data();

        let Some(NavAid::Waypoint(tuborg)) = nd.find_terminal_waypoint("EKCH", "TUBORG") else {
            panic!("EKCH TUBORG should be a terminal waypoint");
        };
        assert_eq!(tuborg.usage, WaypointUsage::VFROnly);
        assert_eq!(
            tuborg.coordinate(),
            geo::Point::new(12.59888889, 55.71527778)
        );
    }

    #[test]
    fn loads_points_without_aerodrome_as_enroute_waypoints() {
        let nd = navigation_data();

        let Some(NavAid::Waypoint(birka)) = nd.find("BIRKA") else {
            panic!("BIRKA should be a waypoint");
        };
        assert_eq!(birka.region, Region::Enroute);
        assert_eq!(birka.usage, WaypointUsage::Unknown);
    }

    #[test]
    fn loads_aerodrome_as_airport() {
        let nd = navigation_data();

        let Some(NavAid::Airport(ekrk)) = nd.find("EKRK") else {
            panic!("EKRK should be an airport");
        };
        assert_eq!(ekrk.name, "KØBENHAVN/ROSKILDE");
        assert_eq!(ekrk.iata_designator, "RKE");
        assert_eq!(ekrk.coordinate(), geo::Point::new(12.13142778, 55.58556667));
        assert_eq!(ekrk.elevation, VerticalDistance::Msl(146));
    }

    #[test]
    fn loads_runway_with_declared_distances() {
        let nd = navigation_data();

        let Some(NavAid::Airport(ekrk)) = nd.find("EKRK") else {
            panic!("EKRK should be an airport");
        };
        assert_eq!(
            ekrk.runways,
            [Runway {
                designator: "29".to_string(),
                bearing: Angle::m(292.0),
                length: Length::m(1799.0),
                tora: Some(Length::m(1799.0)),
                toda: None,
                lda: Some(Length::m(1740.0)),
                displaced_threshold: Some(Length::m(59.0)),
                surface: Some(RunwaySurface::Asphalt),
                slope: None,
                elev: VerticalDistance::Gnd,
            }]
        );
    }

    #[test]
    fn skips_aerodrome_without_icao_location_indicator_with_its_points() {
        let nd = navigation_data();

        assert!(nd.find("EKBJE1").is_none());
        assert!(nd.find("BJERRE").is_none());
        assert!(nd.errors().is_empty(), "{:?}", nd.errors());
    }

    #[test]
    fn rejects_point_in_other_datum_than_wgs84() {
        let point = designated_point("TUBORG", "VFR-MRP", None).replace(">WGE<", ">EUS<");
        let xml = format!(
            r#"<OFMX-Snapshot version="0.1" effective="2026-11-22T19:44:36Z">
                {point}
            </OFMX-Snapshot>"#
        );
        let nd = NavigationData::try_from_ofmx(xml.as_bytes()).expect("OFMX should be readable");

        assert!(nd.find("TUBORG").is_none());
        assert!(matches!(nd.errors(), [Error::InvalidOfmx(_)]));
    }

    #[test]
    fn takes_cycle_from_effective_date() {
        let nd = navigation_data();
        assert_eq!(nd.cycle(), Some(&AiracCycle::new(26, 11)));
    }
}
