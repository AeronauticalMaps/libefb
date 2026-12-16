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

use std::collections::{HashMap, HashSet};

use geo::{Bearing, Closest, Distance, Geodesic, HaversineClosestPoint};
use log::{debug, info, trace, warn};
use ofmx::{
    AseUid, CodeActivity, CodeClassAs, CodeCompositionSfc, CodeDatum, CodeDayPeriod, CodeDistVer,
    CodeTypeAirspaceVertex, CodeTypeAs, CodeTypeBorderVertex, CodeTypeDeclDistRwy, CodeTypeDesigPt,
    GbrUid, RdnUid, RwyUid, UomDistHorz, UomDistVer, UomElev,
};

use super::{interpolate_arc, interpolate_circle};
use crate::error::Error;
use crate::measurements::{Angle, Length, LengthUnit};
use crate::nd::{
    AiracCycle, Airport, Airspace, AirspaceActivity, AirspaceClassification, AirspaceType,
    LocationIndicator, NavigationData, Region, Runway, RunwaySurface, SourceFormat, Waypoint,
    WaypointUsage,
};
use crate::VerticalDistance;

/// The distance in metres within which an airspace vertex of an FNT and
/// the vertex after it lie on the geographical border (AICM 4.5,
/// AIRSPACE_VERTEX).
const FNT_TOLERANCE_M: f64 = 30.0;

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
    /// their runways and points. Airspaces get their polygon from their
    /// border, or from the border of the airspace with the same extent.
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

        let borders: HashMap<&AseUid, &ofmx::AirspaceBorder> = snapshot
            .airspace_borders()
            .iter()
            .map(|border| (&border.ase_uid, border))
            .collect();

        let same_extents: HashMap<&AseUid, Option<&AseUid>> = snapshot
            .airspace_derived_geometries()
            .iter()
            .map(|adg| (&adg.ase_uid, adg.ase_uid_same_extent.as_ref()))
            .collect();

        let geographical_borders: HashMap<&GbrUid, &ofmx::GeographicalBorder> = snapshot
            .geographical_borders()
            .iter()
            .map(|gbr| (&gbr.gbr_uid, gbr))
            .collect();

        let shapes: HashSet<&AseUid> = same_extents.values().flatten().copied().collect();

        let mut builder = NavigationData::builder();
        let mut airports = 0u32;
        let mut runways = 0u32;
        let mut waypoints = 0u32;
        let mut airspaces = 0u32;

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

        for ase in snapshot.airspaces() {
            match airspace(ase, &borders, &same_extents, &shapes, &geographical_borders) {
                Ok(Some(asp)) => {
                    trace!("loaded airspace {}", asp.name);
                    builder.add_airspace(asp);
                    airspaces += 1;
                }
                Ok(None) => {}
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
            "OFMX loading complete: {} airports, {} runways, {} waypoints, {} airspaces",
            airports, runways, waypoints, airspaces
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

/// Converts an airspace with its border, or with the border of the
/// airspace with the same extent. Returns `None` for an airspace of a
/// type that has no airspace type, and for one without vertical limits
/// that only gives its extent to the airspaces in `shapes`.
fn airspace(
    ase: &ofmx::Airspace,
    borders: &HashMap<&AseUid, &ofmx::AirspaceBorder>,
    same_extents: &HashMap<&AseUid, Option<&AseUid>>,
    shapes: &HashSet<&AseUid>,
    geographical_borders: &HashMap<&GbrUid, &ofmx::GeographicalBorder>,
) -> Result<Option<Airspace>, Error> {
    let name = ase
        .txt_name
        .as_deref()
        .or(ase.ase_uid.code_id.as_deref())
        .ok_or_else(|| Error::InvalidOfmx("airspace has no name".to_string()))?;

    let Some(airspace_type) = airspace_type(ase) else {
        trace!(
            "skip airspace {name} of type {}",
            ase.ase_uid
                .code_type
                .as_ref()
                .map_or("-", CodeTypeAs::as_str)
        );
        return Ok(None);
    };

    if ase.val_dist_ver_upper.is_none()
        && ase.val_dist_ver_lower.is_none()
        && shapes.contains(&ase.ase_uid)
    {
        trace!("skip airspace {name} without vertical limits, which only gives its extent");
        return Ok(None);
    }

    let border = match (borders.get(&ase.ase_uid), same_extents.get(&ase.ase_uid)) {
        (Some(border), _) => border,
        (None, Some(Some(same_extent))) => borders.get(*same_extent).ok_or_else(|| {
            Error::InvalidOfmx(format!(
                "airspace {name} has the extent of airspace {:?}, which has no border",
                same_extent.code_id
            ))
        })?,
        // TODO: Union the airspaces of an aggregation, once the ofmx
        // crate reads them.
        (None, Some(None)) => {
            return Err(Error::InvalidOfmx(format!(
                "airspace {name} is an aggregation of airspaces"
            )))
        }
        (None, None) => return Err(Error::InvalidOfmx(format!("airspace {name} has no border"))),
    };

    Ok(Some(Airspace {
        name: name.to_string(),
        airspace_type,
        classification: ase.code_class.as_ref().and_then(classification),
        ceiling: vertical_limit(
            name,
            ase.code_dist_ver_upper.as_ref(),
            ase.val_dist_ver_upper,
            ase.uom_dist_ver_upper.as_ref(),
        )?,
        floor: vertical_limit(
            name,
            ase.code_dist_ver_lower.as_ref(),
            ase.val_dist_ver_lower,
            ase.uom_dist_ver_lower.as_ref(),
        )?,
        polygon: polygon(name, border, geographical_borders)?,
    }))
}

fn airspace_type(ase: &ofmx::Airspace) -> Option<AirspaceType> {
    match ase.ase_uid.code_type.as_ref()? {
        // an airspace of a class only, e.g. a class E area, is taken as a
        // control area, as in AIXM
        CodeTypeAs::CTA | CodeTypeAs::CTA_P | CodeTypeAs::CLASS => Some(AirspaceType::CTA),
        CodeTypeAs::CTR | CodeTypeAs::CTR_P => Some(AirspaceType::CTR),
        CodeTypeAs::TMA | CodeTypeAs::TMA_P => Some(AirspaceType::TMA),
        CodeTypeAs::R | CodeTypeAs::R_AMC => Some(AirspaceType::Restricted),
        CodeTypeAs::D | CodeTypeAs::D_AMC => Some(AirspaceType::Danger),
        CodeTypeAs::P => Some(AirspaceType::Prohibited),
        CodeTypeAs::A => Some(AirspaceType::Alert {
            activity: ase.code_activity.as_ref().and_then(activity),
        }),
        CodeTypeAs::TMZ => Some(AirspaceType::TMZ),
        CodeTypeAs::RMZ => Some(AirspaceType::RMZ),
        _ => None,
    }
}

fn activity(activity: &CodeActivity) -> Option<AirspaceActivity> {
    match activity {
        CodeActivity::TFC_AD => Some(AirspaceActivity::AerodromeTraffic),
        CodeActivity::TFC_HELI => Some(AirspaceActivity::HelicopterTraffic),
        CodeActivity::TRG => Some(AirspaceActivity::Training),
        CodeActivity::ACROBAT => Some(AirspaceActivity::Aerobatics),
        CodeActivity::AIRSHOW => Some(AirspaceActivity::AirShow),
        CodeActivity::SPORT => Some(AirspaceActivity::AirSports),
        CodeActivity::ULM => Some(AirspaceActivity::Ultralight),
        CodeActivity::GLIDER => Some(AirspaceActivity::Gliding),
        CodeActivity::PARAGLIDER => Some(AirspaceActivity::Paragliding),
        CodeActivity::HANGGLIDER => Some(AirspaceActivity::HangGliding),
        CodeActivity::PARACHUTE => Some(AirspaceActivity::Parachuting),
        CodeActivity::DROP => Some(AirspaceActivity::AirDrop),
        CodeActivity::BALLOON => Some(AirspaceActivity::Ballooning),
        CodeActivity::ASCENT => Some(AirspaceActivity::Radiosonde),
        CodeActivity::SPACEFLT => Some(AirspaceActivity::SpaceFlight),
        CodeActivity::UAV => Some(AirspaceActivity::UAV),
        CodeActivity::WORK => Some(AirspaceActivity::AerialWork),
        CodeActivity::DUSTING => Some(AirspaceActivity::CropDusting),
        CodeActivity::FIRE => Some(AirspaceActivity::FireFighting),
        CodeActivity::MILOPS => Some(AirspaceActivity::Military),
        CodeActivity::REFUEL => Some(AirspaceActivity::AirRefuelling),
        CodeActivity::JETCLIMB => Some(AirspaceActivity::JetClimbing),
        CodeActivity::EXERCISE => Some(AirspaceActivity::InterceptionExercise),
        CodeActivity::TOWING => Some(AirspaceActivity::TargetTowing),
        CodeActivity::NAVAL => Some(AirspaceActivity::NavalExercise),
        CodeActivity::MISSILES => Some(AirspaceActivity::Missiles),
        CodeActivity::AIRGUN => Some(AirspaceActivity::AirGunnery),
        CodeActivity::ARTILERY => Some(AirspaceActivity::Artillery),
        CodeActivity::SHOOT => Some(AirspaceActivity::Shooting),
        CodeActivity::BLAST => Some(AirspaceActivity::Blasting),
        CodeActivity::WATERBLAST => Some(AirspaceActivity::UnderwaterBlasting),
        CodeActivity::ANTIHAIL => Some(AirspaceActivity::AntiHail),
        CodeActivity::BIRD => Some(AirspaceActivity::Birds),
        CodeActivity::BIRD_MGR => Some(AirspaceActivity::BirdMigration),
        CodeActivity::FIREWORK => Some(AirspaceActivity::Fireworks),
        CodeActivity::HI_RADIO => Some(AirspaceActivity::HighIntensityRadio),
        CodeActivity::HI_LIGHT => Some(AirspaceActivity::HighIntensityLight),
        CodeActivity::LASER => Some(AirspaceActivity::Laser),
        CodeActivity::NATURE => Some(AirspaceActivity::NatureReserve),
        CodeActivity::FAUNA => Some(AirspaceActivity::Fauna),
        CodeActivity::NO_NOISE => Some(AirspaceActivity::NoiseAbatement),
        CodeActivity::ACCIDENT => Some(AirspaceActivity::AccidentInvestigation),
        CodeActivity::POPULATION => Some(AirspaceActivity::Population),
        CodeActivity::VIP => Some(AirspaceActivity::VIP),
        CodeActivity::VIP_PRES => Some(AirspaceActivity::HeadOfState),
        CodeActivity::VIP_VICE => Some(AirspaceActivity::ViceHeadOfState),
        CodeActivity::OIL => Some(AirspaceActivity::Oil),
        CodeActivity::GAZ => Some(AirspaceActivity::Gas),
        CodeActivity::IND_OIL => Some(AirspaceActivity::Refinery),
        CodeActivity::IND_CHEM => Some(AirspaceActivity::ChemicalPlant),
        CodeActivity::IND_NUCLEAR => Some(AirspaceActivity::NuclearPlant),
        CodeActivity::TECHNICAL => Some(AirspaceActivity::Technical),
        CodeActivity::ATS => Some(AirspaceActivity::ATS),
        CodeActivity::PROCEDURE => Some(AirspaceActivity::Procedure),
        _ => None,
    }
}

fn classification(class: &CodeClassAs) -> Option<AirspaceClassification> {
    match class {
        CodeClassAs::A => Some(AirspaceClassification::A),
        CodeClassAs::B => Some(AirspaceClassification::B),
        CodeClassAs::C => Some(AirspaceClassification::C),
        CodeClassAs::D => Some(AirspaceClassification::D),
        CodeClassAs::E => Some(AirspaceClassification::E),
        CodeClassAs::F => Some(AirspaceClassification::F),
        CodeClassAs::G => Some(AirspaceClassification::G),
        _ => None,
    }
}

/// Converts the upper or lower limit of the airspace `name` with its
/// reference: a flight level or pressure altitude at standard pressure,
/// an altitude by QNH, an altitude above mean sea level or a height
/// above the surface.
fn vertical_limit(
    name: &str,
    reference: Option<&CodeDistVer>,
    value: Option<f64>,
    uom: Option<&UomDistVer>,
) -> Result<VerticalDistance, Error> {
    let value = value
        .ok_or_else(|| Error::InvalidOfmx(format!("airspace {name} has no vertical limit")))?;

    match (reference, uom) {
        (Some(CodeDistVer::STD), Some(UomDistVer::FL)) => u16::try_from(value.round() as i64)
            .map(VerticalDistance::Fl)
            .map_err(|_| Error::InvalidOfmx(format!("airspace {name} has FL {value}"))),
        // standard metres are tens of metres at standard pressure
        (Some(CodeDistVer::STD), Some(UomDistVer::SM)) => {
            pressure_altitude(name, Length::m(value as f32 * 10.0))
        }
        (Some(CodeDistVer::STD), Some(UomDistVer::FT)) => {
            pressure_altitude(name, Length::ft(value as f32))
        }
        (Some(CodeDistVer::STD), Some(UomDistVer::M)) => {
            pressure_altitude(name, Length::m(value as f32))
        }
        (Some(CodeDistVer::QNH), Some(uom)) => {
            feet(name, value, uom).map(VerticalDistance::Altitude)
        }
        (Some(CodeDistVer::ALT), Some(uom)) => feet(name, value, uom).map(VerticalDistance::Msl),
        (Some(CodeDistVer::HEI), Some(uom)) => match feet(name, value, uom)? {
            0 => Ok(VerticalDistance::Gnd),
            ft => Ok(VerticalDistance::Agl(ft)),
        },
        // FIXME: Convert a height by QFE, which refers to the elevation of
        // the aerodrome, once VerticalDistance can express it.
        // FIXME: Convert a height above the WGS 84 ellipsoid (W84) to an
        // altitude above mean sea level, which needs the geoid.
        _ => Err(Error::InvalidOfmx(format!(
            "airspace {name} has an unsupported vertical limit {value} {uom:?} {reference:?}"
        ))),
    }
}

/// Converts a vertical distance of the airspace `name` in feet or metres
/// to feet.
fn feet(name: &str, value: f64, uom: &UomDistVer) -> Result<u16, Error> {
    let length = match uom {
        UomDistVer::FT => Length::ft(value as f32),
        UomDistVer::M => Length::m(value as f32),
        uom => {
            return Err(Error::InvalidOfmx(format!(
                "airspace {name} has a vertical limit in {uom}"
            )))
        }
    };

    let ft = *length.convert_to(LengthUnit::Feet).value();

    u16::try_from(ft.round() as i64)
        .map_err(|_| Error::InvalidOfmx(format!("airspace {name} has a limit of {ft} ft")))
}

/// Converts a pressure altitude of the airspace `name` to feet.
fn pressure_altitude(name: &str, length: Length) -> Result<VerticalDistance, Error> {
    let ft = *length.convert_to(LengthUnit::Feet).value();

    i16::try_from(ft.round() as i64)
        .map(VerticalDistance::PressureAltitude)
        .map_err(|_| Error::InvalidOfmx(format!("airspace {name} has a limit of {ft} ft")))
}

/// Converts the border of the airspace `name` to a polygon.
fn polygon(
    name: &str,
    border: &ofmx::AirspaceBorder,
    geographical_borders: &HashMap<&GbrUid, &ofmx::GeographicalBorder>,
) -> Result<geo::Polygon<f64>, Error> {
    if let Some(circle) = &border.circle {
        let centre = position(
            name,
            circle.geo_lat_cen,
            circle.geo_long_cen,
            circle.code_datum.as_ref(),
        )?;
        let radius = circle
            .val_radius
            .ok_or_else(|| Error::InvalidOfmx(format!("airspace {name} has no radius")))?;
        let ring = interpolate_circle(centre, length(radius, circle.uom_radius.as_ref())?);

        return Ok(geo::Polygon::new(geo::LineString::new(ring), vec![]));
    }

    let vertices = border
        .avx
        .iter()
        .map(|avx| position(name, avx.geo_lat, avx.geo_long, avx.code_datum.as_ref()))
        .collect::<Result<Vec<_>, _>>()?;

    let mut coords = Vec::with_capacity(vertices.len());

    for (i, (avx, &vertex)) in border.avx.iter().zip(&vertices).enumerate() {
        // the path of the last vertex leads back to the first
        let next = vertices[(i + 1) % vertices.len()];
        coords.push(vertex.0);

        match &avx.code_type {
            // a great circle and a rhumb line become a straight edge of
            // the polygon, as in AIXM
            Some(CodeTypeAirspaceVertex::GRC | CodeTypeAirspaceVertex::RHL) => {}
            Some(code_type @ (CodeTypeAirspaceVertex::CWA | CodeTypeAirspaceVertex::CCA)) => {
                let centre = position(
                    name,
                    avx.geo_lat_arc,
                    avx.geo_long_arc,
                    avx.code_datum.as_ref(),
                )?;

                coords.extend(arc(
                    centre,
                    vertex,
                    next,
                    *code_type == CodeTypeAirspaceVertex::CWA,
                ));
            }
            Some(CodeTypeAirspaceVertex::ABE) => {
                let through = position(
                    name,
                    avx.geo_lat_arc,
                    avx.geo_long_arc,
                    avx.code_datum.as_ref(),
                )?;
                let centre = circumcentre(vertex, through, next).ok_or_else(|| {
                    Error::InvalidOfmx(format!(
                        "airspace {name} has an arc whose three points define no circle"
                    ))
                })?;

                // the arc runs clockwise if the point it runs through
                // comes first when turning clockwise from this vertex
                let start = Geodesic.bearing(centre, vertex);
                let clockwise = (Geodesic.bearing(centre, through) - start).rem_euclid(360.0)
                    < (Geodesic.bearing(centre, next) - start).rem_euclid(360.0);

                coords.extend(arc(centre, vertex, next, clockwise));
            }
            Some(CodeTypeAirspaceVertex::FNT) => {
                let gbr_uid = avx.gbr_uid.as_ref().ok_or_else(|| {
                    Error::InvalidOfmx(format!("airspace {name} follows no geographical border"))
                })?;
                let gbr = geographical_borders.get(gbr_uid).ok_or_else(|| {
                    Error::InvalidOfmx(format!(
                        "airspace {name} follows unknown geographical border {:?}",
                        gbr_uid.txt_name
                    ))
                })?;

                coords.extend(follow_border(name, gbr, vertex, next)?);
            }
            code_type => {
                return Err(Error::InvalidOfmx(format!(
                    "airspace {name} has an unsupported border vertex {}",
                    code_type
                        .as_ref()
                        .map_or("-", CodeTypeAirspaceVertex::as_str)
                )))
            }
        }
    }

    if coords.len() < 3 {
        return Err(Error::InvalidOfmx(format!(
            "airspace {name} has fewer than three positions"
        )));
    }

    Ok(geo::Polygon::new(geo::LineString::new(coords), vec![]))
}

/// Returns the positions of the arc around `centre` from `vertex` to the
/// position before `next`, which follows the arc as vertex itself.
fn arc(
    centre: geo::Point<f64>,
    vertex: geo::Point<f64>,
    next: geo::Point<f64>,
    clockwise: bool,
) -> Vec<geo::Coord<f64>> {
    // the distances of both ends from the centre differ by 1% at most
    // (AICM 4.5, AIRSPACE_VERTEX), so the arc runs at the distance of
    // this vertex
    let mut arc = interpolate_arc(
        centre,
        Length::m(Geodesic.distance(centre, vertex) as f32),
        Angle::t(Geodesic.bearing(centre, vertex) as f32),
        Angle::t(Geodesic.bearing(centre, next) as f32),
        clockwise,
    );

    arc.pop();
    arc
}

/// Returns the centre of the circle through the points `a`, `b` and `c`
/// on the sphere, as AICM 4.5 (AIRSPACE_CIRCLE_VERTEX) approximates the
/// earth for arcs, or `None` if the points coincide or lie on one great
/// circle.
fn circumcentre(
    a: geo::Point<f64>,
    b: geo::Point<f64>,
    c: geo::Point<f64>,
) -> Option<geo::Point<f64>> {
    let unit_vector = |point: geo::Point<f64>| {
        let (lat, long) = (point.y().to_radians(), point.x().to_radians());
        [lat.cos() * long.cos(), lat.cos() * long.sin(), lat.sin()]
    };
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];

    let (a, b, c) = (unit_vector(a), unit_vector(b), unit_vector(c));
    let (ab, ac) = (sub(b, a), sub(c, a));

    // the centre is on the normal of the plane through the three points,
    // on the side of the points
    let normal = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    let len = normal.iter().map(|n| n * n).sum::<f64>().sqrt();
    let side = normal.iter().zip(a).map(|(n, a)| n * a).sum::<f64>() / len;

    // the points coincide, which leaves no plane, or the plane runs
    // through the centre of the earth
    if side.is_nan() || side == 0.0 {
        return None;
    }

    let [x, y, z] = normal.map(|n| n * side.signum() / len);
    Some(geo::Point::new(
        y.atan2(x).to_degrees(),
        z.asin().to_degrees(),
    ))
}

/// Returns the vertices of the geographical border `gbr` that the
/// airspace `name` follows from the vertex `from` to the vertex `to`.
fn follow_border(
    name: &str,
    gbr: &ofmx::GeographicalBorder,
    from: geo::Point<f64>,
    to: geo::Point<f64>,
) -> Result<Vec<geo::Coord<f64>>, Error> {
    let border = gbr.gbr_uid.txt_name.as_deref().unwrap_or_default();

    // the border is an open line of great circles, whose last vertex is
    // the END (AICM 4.5, GEO_BORDER)
    let Some((last, path)) = gbr.gbv.split_last() else {
        return Err(Error::InvalidOfmx(format!(
            "border {border} has no vertices"
        )));
    };
    if last.code_type != Some(CodeTypeBorderVertex::END)
        || path
            .iter()
            .any(|gbv| gbv.code_type != Some(CodeTypeBorderVertex::GRC))
    {
        return Err(Error::InvalidOfmx(format!(
            "border {border} is not a line of great circles that ends with END"
        )));
    }

    let vertices = gbr
        .gbv
        .iter()
        .map(|gbv| position(name, gbv.geo_lat, gbv.geo_long, gbv.code_datum.as_ref()))
        .collect::<Result<Vec<_>, _>>()?;

    if vertices.first() == vertices.last() {
        return Err(Error::InvalidOfmx(format!("border {border} is not open")));
    }

    let from = segment_at(name, border, &vertices, from)?;
    let to = segment_at(name, border, &vertices, to)?;

    // the open line doesn't intersect itself (AICM 4.5, GEO_BORDER), so
    // the path runs over the vertices between both segments
    Ok(if from <= to {
        vertices[from + 1..=to]
            .iter()
            .map(|vertex| vertex.0)
            .collect()
    } else {
        vertices[to + 1..=from]
            .iter()
            .rev()
            .map(|vertex| vertex.0)
            .collect()
    })
}

/// Returns the index of the segment of the geographical border with the
/// `vertices` that `point` of the airspace `name` lies on, within the
/// tolerance of an FNT. The segment with that index starts at the vertex
/// with the same index.
fn segment_at(
    name: &str,
    border: &str,
    vertices: &[geo::Point<f64>],
    point: geo::Point<f64>,
) -> Result<usize, Error> {
    vertices
        .windows(2)
        .enumerate()
        .filter_map(|(i, ends)| {
            match geo::Line::new(ends[0], ends[1]).haversine_closest_point(&point) {
                Closest::Intersection(closest) | Closest::SinglePoint(closest) => {
                    Some((i, Geodesic.distance(point, closest)))
                }
                Closest::Indeterminate => None,
            }
        })
        .filter(|&(_, distance)| distance <= FNT_TOLERANCE_M)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(i, _)| i)
        .ok_or_else(|| {
            Error::InvalidOfmx(format!(
                "airspace {name} has a vertex at {point:?}, which is not on border {border}"
            ))
        })
}

/// Returns the position of a vertex of the airspace `name`.
fn position(
    name: &str,
    lat: Option<f64>,
    long: Option<f64>,
    datum: Option<&CodeDatum>,
) -> Result<geo::Point<f64>, Error> {
    let (Some(lat), Some(long)) = (lat, long) else {
        return Err(Error::InvalidOfmx(format!(
            "airspace {name} has a vertex without position"
        )));
    };

    // TODO: Transform the position to WGS 84 instead of rejecting it.
    if datum != Some(&CodeDatum::WGE) {
        return Err(Error::InvalidOfmx(format!(
            "airspace {name} is not in WGS 84 but in {}",
            datum.map_or("-", CodeDatum::as_str)
        )));
    }

    Ok(geo::Point::new(long, lat))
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

    // the restricted area EKR737 FUGLEBJERG and the class E airspace of
    // BILLUND with the CTA that gives its extent, of the open flightmaps
    // data of Denmark
    const R_EKA23: &str = r#"
        <Ase>
            <AseUid mid="4be62897-8865-3310-a26f-3f31c524d467" region="EKDK">
                <codeType>R</codeType>
                <codeId>EKA23</codeId>
            </AseUid>
            <txtName>EKR737 FUGLEBJERG</txtName>
            <codeDistVerUpper>ALT</codeDistVerUpper>
            <valDistVerUpper>1500</valDistVerUpper>
            <uomDistVerUpper>FT</uomDistVerUpper>
            <codeDistVerLower>HEI</codeDistVerLower>
            <valDistVerLower>0</valDistVerLower>
            <uomDistVerLower>FT</uomDistVerLower>
        </Ase>
        <Abd>
            <AbdUid mid="77eda0e1-e933-98c5-5547-aaab47e61bdd">
                <AseUid mid="4be62897-8865-3310-a26f-3f31c524d467" region="EKDK">
                    <codeType>R</codeType>
                    <codeId>EKA23</codeId>
                </AseUid>
            </AbdUid>
            <Avx>
                <codeType>CWA</codeType>
                <geoLat>55.36157706N</geoLat>
                <geoLong>011.47305556E</geoLong>
                <codeDatum>WGE</codeDatum>
                <geoLatArc>55.31166667N</geoLatArc>
                <geoLongArc>011.47305556E</geoLongArc>
            </Avx>
        </Abd>"#;

    const CLASS_BILLUND: &str = r#"
        <Ase>
            <AseUid mid="d955025f-2859-90b5-a07a-2e157a97023e" region="EKDK">
                <codeType>CLASS</codeType>
                <codeId>668C9BEC3F</codeId>
            </AseUid>
            <txtName>BILLUND</txtName>
            <codeClass>E</codeClass>
            <codeDistVerUpper>STD</codeDistVerUpper>
            <valDistVerUpper>125</valDistVerUpper>
            <uomDistVerUpper>FL</uomDistVerUpper>
            <codeDistVerLower>ALT</codeDistVerLower>
            <valDistVerLower>3500</valDistVerLower>
            <uomDistVerLower>FT</uomDistVerLower>
        </Ase>
        <Adg>
            <AdgUid mid="9757852b-2329-d53d-6f32-0c0f77cb1cdc">
                <AseUid mid="d955025f-2859-90b5-a07a-2e157a97023e" region="EKDK">
                    <codeType>CLASS</codeType>
                    <codeId>668C9BEC3F</codeId>
                </AseUid>
            </AdgUid>
            <AseUidSameExtent mid="38be9d16-2530-e33b-5232-24d5f708e19a" region="EKDK">
                <codeType>CTA</codeType>
                <codeId>EK698</codeId>
            </AseUidSameExtent>
        </Adg>"#;

    const CTA_BILLUND: &str = r#"
        <Ase>
            <AseUid mid="38be9d16-2530-e33b-5232-24d5f708e19a" region="EKDK">
                <codeType>CTA</codeType>
                <codeId>EK698</codeId>
            </AseUid>
            <txtName>BILLUND</txtName>
        </Ase>
        <Abd>
            <AbdUid mid="8cfb5669-637a-f670-ab61-c725c9edaafb">
                <AseUid mid="38be9d16-2530-e33b-5232-24d5f708e19a" region="EKDK">
                    <codeType>CTA</codeType>
                    <codeId>EK698</codeId>
                </AseUid>
            </AbdUid>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>56.05466667N</geoLat>
                <geoLong>009.49872222E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.88272222N</geoLat>
                <geoLong>009.91541667E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.49936111N</geoLat>
                <geoLong>009.91541667E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.40572222N</geoLat>
                <geoLong>008.00202778E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.61602778N</geoLat>
                <geoLong>008.14869444E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>56.08825000N</geoLat>
                <geoLong>008.07783333E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>56.05466667N</geoLat>
                <geoLong>009.49872222E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
        </Abd>"#;

    // the CTR KASTRUP of the open flightmaps data of Denmark, which
    // follows the border with Sweden from its vertex 11 to 14, and the
    // border shortened to its vertices 10 to 14, with the last as END
    const CTR_KASTRUP: &str = r#"
        <Ase>
            <AseUid mid="e79fc3bc-f89e-64b8-2adc-ef413df70574" region="EKDK">
                <codeType>CTR</codeType>
                <codeId>KASTRUP</codeId>
            </AseUid>
            <txtName>KASTRUP</txtName>
            <codeClass>D</codeClass>
            <codeDistVerUpper>ALT</codeDistVerUpper>
            <valDistVerUpper>1500</valDistVerUpper>
            <uomDistVerUpper>FT</uomDistVerUpper>
            <codeDistVerLower>HEI</codeDistVerLower>
            <valDistVerLower>0</valDistVerLower>
            <uomDistVerLower>FT</uomDistVerLower>
        </Ase>
        <Abd>
            <AbdUid mid="8be8eb09-5630-aa95-92ac-f8a8a5243759">
                <AseUid mid="e79fc3bc-f89e-64b8-2adc-ef413df70574" region="EKDK">
                    <codeType>CTR</codeType>
                    <codeId>KASTRUP</codeId>
                </AseUid>
            </AbdUid>
            <Avx>
                <GbrUid mid="d579a31a-e88d-d586-12e7-470c68b18715">
                    <txtName>DENMARK_SWEDEN</txtName>
                </GbrUid>
                <codeType>FNT</codeType>
                <geoLat>55.73222222N</geoLat>
                <geoLong>012.80944444E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.61361111N</geoLat>
                <geoLong>012.88027778E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.48277778N</geoLat>
                <geoLong>012.73222222E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.48277778N</geoLat>
                <geoLong>012.43222222E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.59944444N</geoLat>
                <geoLong>012.36555556E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.69944444N</geoLat>
                <geoLong>012.43222222E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.73222222N</geoLat>
                <geoLong>012.80944444E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
        </Abd>
        <Gbr>
            <GbrUid mid="d579a31a-e88d-d586-12e7-470c68b18715">
                <txtName>DENMARK_SWEDEN</txtName>
            </GbrUid>
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>55.83555556N</geoLat>
                <geoLong>012.69916667E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>55.73222222N</geoLat>
                <geoLong>012.80944444E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>55.69833333N</geoLat>
                <geoLong>012.84555556E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>55.64333333N</geoLat>
                <geoLong>012.89388889E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>END</codeType>
                <geoLat>55.61361111N</geoLat>
                <geoLong>012.88027778E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
        </Gbr>"#;

    fn airspace_data(members: &[&str]) -> NavigationData {
        let members = members.concat();
        let xml = format!(
            r#"<OFMX-Snapshot version="0.1" effective="2026-11-22T19:44:36Z">
                {members}
            </OFMX-Snapshot>"#
        );

        NavigationData::try_from_ofmx(xml.as_bytes()).expect("OFMX should be readable")
    }

    fn airspaces_at(nd: &NavigationData, point: geo::Point<f64>) -> Vec<&Airspace> {
        nd.at(&point, Length::nm(0.0))
            .filter_map(|item| match item {
                crate::nd::NavigationItem::Airspace(airspace) => Some(airspace),
                crate::nd::NavigationItem::NavAid(_) => None,
            })
            .collect()
    }

    #[test]
    fn loads_airspace_with_arc_around_centre() {
        let nd = airspace_data(&[R_EKA23]);
        assert!(nd.errors().is_empty(), "{:?}", nd.errors());

        // the arc starts and ends at its only vertex, 3 NM north of the
        // centre, and closes the circle
        let centre = airspaces_at(&nd, geo::Point::new(11.47305556, 55.31166667));
        assert_eq!(centre.len(), 1);
        assert_eq!(centre[0].name, "EKR737 FUGLEBJERG");
        assert_eq!(centre[0].airspace_type, AirspaceType::Restricted);
        assert_eq!(centre[0].floor, VerticalDistance::Gnd);
        assert_eq!(centre[0].ceiling, VerticalDistance::Msl(1500));

        // 2.5 NM south and 4.1 NM north of the centre
        assert_eq!(
            airspaces_at(&nd, geo::Point::new(11.47305556, 55.27)).len(),
            1
        );
        assert!(airspaces_at(&nd, geo::Point::new(11.47305556, 55.38)).is_empty());
    }

    #[test]
    fn takes_polygon_from_airspace_with_same_extent() {
        let nd = airspace_data(&[CLASS_BILLUND, CTA_BILLUND]);

        let billund = airspaces_at(&nd, geo::Point::new(9.0, 55.75));
        assert_eq!(billund.len(), 1);
        assert_eq!(billund[0].name, "BILLUND");
        assert_eq!(billund[0].airspace_type, AirspaceType::CTA);
        assert_eq!(billund[0].classification, Some(AirspaceClassification::E));
        assert_eq!(billund[0].floor, VerticalDistance::Msl(3500));
        assert_eq!(billund[0].ceiling, VerticalDistance::Fl(125));
    }

    #[test]
    fn follows_geographical_border() {
        let nd = airspace_data(&[CTR_KASTRUP]);
        assert!(nd.errors().is_empty(), "{:?}", nd.errors());

        // east of the straight line between both ends of the FNT, but west
        // of the border
        let kastrup = airspaces_at(&nd, geo::Point::new(12.88, 55.645));
        assert_eq!(kastrup.len(), 1);
        assert_eq!(kastrup[0].name, "KASTRUP");
        assert_eq!(kastrup[0].airspace_type, AirspaceType::CTR);
    }

    #[test]
    fn rejects_vertex_of_fnt_off_the_border() {
        // 111 m north of the border vertex, and more than 30 m off both
        // segments at it
        let xml = CTR_KASTRUP.replacen(
            "<geoLat>55.73222222N</geoLat>",
            "<geoLat>55.73322222N</geoLat>",
            1,
        );
        let nd = airspace_data(&[&xml]);
        assert!(matches!(nd.errors(), [Error::InvalidOfmx(_)]));
    }

    /// Returns EKR737 FUGLEBJERG with a border, constructed from the
    /// schema, that runs from the north of its circle as arc through
    /// `through` to the south, and back on a great circle.
    fn half_of_eka23(through: &str) -> String {
        let border = format!(
            r#"<Avx>
                <codeType>ABE</codeType>
                <geoLat>55.36157706N</geoLat>
                <geoLong>011.47305556E</geoLong>
                <codeDatum>WGE</codeDatum>
                {through}
            </Avx>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.26175628N</geoLat>
                <geoLong>011.47305556E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>"#
        );

        let start = R_EKA23.find("<Avx>").expect("EKA23 should have a vertex");
        let end = R_EKA23.find("</Abd>").expect("EKA23 should have a border");
        format!("{}{border}{}", &R_EKA23[..start], &R_EKA23[end..])
    }

    #[test]
    fn draws_arc_through_point_of_arc() {
        let east = half_of_eka23(
            "<geoLatArc>55.31166667N</geoLatArc><geoLongArc>011.56075387E</geoLongArc>",
        );
        let nd = airspace_data(&[&east]);
        assert!(nd.errors().is_empty(), "{:?}", nd.errors());

        // 1.5 NM east and west of the centre
        assert_eq!(airspaces_at(&nd, geo::Point::new(11.517, 55.3117)).len(), 1);
        assert!(airspaces_at(&nd, geo::Point::new(11.429, 55.3117)).is_empty());

        let west = half_of_eka23(
            "<geoLatArc>55.31166667N</geoLatArc><geoLongArc>011.38535725E</geoLongArc>",
        );
        let nd = airspace_data(&[&west]);

        assert!(airspaces_at(&nd, geo::Point::new(11.517, 55.3117)).is_empty());
        assert_eq!(airspaces_at(&nd, geo::Point::new(11.429, 55.3117)).len(), 1);
    }

    #[test]
    fn skips_airspace_without_vertical_limits_that_gives_its_extent() {
        let nd = airspace_data(&[CLASS_BILLUND, CTA_BILLUND]);
        assert!(nd.errors().is_empty(), "{:?}", nd.errors());
    }

    #[test]
    fn rejects_airspace_without_vertical_limits() {
        let nd = airspace_data(&[CTA_BILLUND]);
        assert!(matches!(nd.errors(), [Error::InvalidOfmx(_)]));
    }

    #[test]
    fn converts_standard_metres_to_pressure_altitude() {
        let xml = R_EKA23
            .replace("<codeDistVerUpper>ALT", "<codeDistVerUpper>STD")
            .replace("<valDistVerUpper>1500", "<valDistVerUpper>150")
            .replace("<uomDistVerUpper>FT", "<uomDistVerUpper>SM");
        let nd = airspace_data(&[&xml]);

        // 150 standard metres are 1500 m at standard pressure
        let centre = airspaces_at(&nd, geo::Point::new(11.47305556, 55.31166667));
        assert_eq!(centre[0].ceiling, VerticalDistance::PressureAltitude(4921));
    }

    #[test]
    fn takes_cycle_from_effective_date() {
        let nd = navigation_data();
        assert_eq!(nd.cycle(), Some(&AiracCycle::new(26, 11)));
    }
}
