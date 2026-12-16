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

use std::fmt;
use std::io::BufRead;

use chrono::{DateTime, NaiveDate};
use quick_xml::events::Event;

use crate::features::{
    AirportHeliport, Airspace, AirspaceBorder, AirspaceDerivedGeometry, DesignatedPoint,
    GeographicalBorder, Runway, RunwayDeclaredDistance, RunwayDirection, DME, NDB, TACAN, VOR,
};
use crate::stream::{attribute, Stream};
use crate::Error;

/// The OFMX version a snapshot is written in.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum Version {
    /// OFMX 0.1
    V0_1,
    /// OFMX 0.2
    V0_2,
}

impl Version {
    fn from_attribute(version: &str) -> Option<Self> {
        match version {
            "0.1" => Some(Self::V0_1),
            "0.2" => Some(Self::V0_2),
            _ => None,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V0_1 => write!(f, "OFMX 0.1"),
            Self::V0_2 => write!(f, "OFMX 0.2"),
        }
    }
}

/// An OFMX snapshot (`OFMX-Snapshot`).
#[derive(Clone, Debug)]
pub struct Snapshot {
    version: Version,
    effective_date: NaiveDate,
    airport_heliports: Vec<AirportHeliport>,
    runways: Vec<Runway>,
    runway_directions: Vec<RunwayDirection>,
    runway_declared_distances: Vec<RunwayDeclaredDistance>,
    designated_points: Vec<DesignatedPoint>,
    vors: Vec<VOR>,
    dmes: Vec<DME>,
    ndbs: Vec<NDB>,
    tacans: Vec<TACAN>,
    airspaces: Vec<Airspace>,
    airspace_borders: Vec<AirspaceBorder>,
    airspace_derived_geometries: Vec<AirspaceDerivedGeometry>,
    geographical_borders: Vec<GeographicalBorder>,
    errors: Vec<Error>,
}

impl Snapshot {
    /// Returns the OFMX version the snapshot is written in.
    pub fn version(&self) -> Version {
        self.version
    }

    /// Returns the date from which on the snapshot is valid, which is the
    /// date of its `effective` attribute.
    pub fn effective_date(&self) -> NaiveDate {
        self.effective_date
    }

    /// Returns the aerodromes and heliports of the snapshot.
    pub fn airport_heliports(&self) -> &[AirportHeliport] {
        &self.airport_heliports
    }

    /// Returns the runways of the snapshot. A runway refers to its
    /// aerodrome by the aerodrome's UID.
    pub fn runways(&self) -> &[Runway] {
        &self.runways
    }

    /// Returns the runway directions of the snapshot. A direction refers
    /// to its runway by the runway's UID.
    pub fn runway_directions(&self) -> &[RunwayDirection] {
        &self.runway_directions
    }

    /// Returns the declared distances of the snapshot. A declared distance
    /// refers to its runway direction by the direction's UID.
    pub fn runway_declared_distances(&self) -> &[RunwayDeclaredDistance] {
        &self.runway_declared_distances
    }

    /// Returns the designated points of the snapshot.
    pub fn designated_points(&self) -> &[DesignatedPoint] {
        &self.designated_points
    }

    /// Returns the VORs of the snapshot.
    pub fn vors(&self) -> &[VOR] {
        &self.vors
    }

    /// Returns the DMEs of the snapshot. A DME that is collocated with a
    /// VOR refers to it by the VOR's UID.
    pub fn dmes(&self) -> &[DME] {
        &self.dmes
    }

    /// Returns the NDBs of the snapshot.
    pub fn ndbs(&self) -> &[NDB] {
        &self.ndbs
    }

    /// Returns the TACANs of the snapshot. A TACAN that is collocated with
    /// a VOR refers to it by the VOR's UID.
    pub fn tacans(&self) -> &[TACAN] {
        &self.tacans
    }

    /// Returns the airspaces of the snapshot.
    pub fn airspaces(&self) -> &[Airspace] {
        &self.airspaces
    }

    /// Returns the borders of the snapshot's airspaces. A border refers to
    /// its airspace by the airspace's UID.
    pub fn airspace_borders(&self) -> &[AirspaceBorder] {
        &self.airspace_borders
    }

    /// Returns the shapes of the snapshot that an airspace takes from
    /// another. Both airspaces are referred to by their UID.
    pub fn airspace_derived_geometries(&self) -> &[AirspaceDerivedGeometry] {
        &self.airspace_derived_geometries
    }

    /// Returns the geographical borders of the snapshot, which a vertex of
    /// an airspace border refers to by the geographical border's UID.
    pub fn geographical_borders(&self) -> &[GeographicalBorder] {
        &self.geographical_borders
    }

    /// Returns the errors of the records that could not be read.
    pub fn errors(&self) -> &[Error] {
        &self.errors
    }
}

/// Reads an OFMX snapshot.
///
/// The snapshot is read as a stream and is never loaded into memory as a
/// whole. Unsupported features are skipped.
///
/// # Errors
///
/// Returns an error if the document is not well-formed XML, if its root
/// element is not an `OFMX-Snapshot` with an `effective` date or if its
/// `version` is not supported. Records with invalid values don't fail the
/// snapshot but are listed in [`Snapshot::errors`].
///
/// # Examples
///
/// ```
/// use chrono::NaiveDate;
/// use ofmx::{read_snapshot, Version};
///
/// # fn main() -> Result<(), ofmx::Error> {
/// let xml = r#"<OFMX-Snapshot version="0.2" effective="2026-11-22T19:44:36Z"/>"#;
///
/// let snapshot = read_snapshot(xml.as_bytes())?;
/// assert_eq!(snapshot.version(), Version::V0_2);
/// let effective_date = NaiveDate::from_ymd_opt(2026, 11, 22).expect("date should be valid");
/// assert_eq!(snapshot.effective_date(), effective_date);
/// # Ok(())
/// # }
/// ```
pub fn read_snapshot<R: BufRead>(reader: R) -> Result<Snapshot, Error> {
    let mut stream = Stream::new(reader);
    let mut buf = Vec::new();

    let (version, effective_date, has_children) = loop {
        buf.clear();
        let (root, has_children) = match stream.read_event_into(&mut buf)? {
            Event::Start(root) => (root, true),
            Event::Empty(root) => (root, false),
            Event::Eof => {
                return Err(Error::InvalidXml(
                    "document has no root element".to_string(),
                ))
            }
            _ => continue,
        };

        if root.local_name().as_ref() != "OFMX-Snapshot" {
            return Err(Error::InvalidSnapshot(format!(
                "root element is {} instead of OFMX-Snapshot",
                root.local_name().as_ref()
            )));
        }

        let version = attribute(&root, "version")?
            .ok_or_else(|| Error::InvalidSnapshot("snapshot has no version".to_string()))?;
        let version = Version::from_attribute(&version)
            .ok_or_else(|| Error::UnknownVersion(version.into_owned()))?;

        let effective = attribute(&root, "effective")?
            .ok_or_else(|| Error::InvalidSnapshot("snapshot has no effective date".to_string()))?;
        let effective_date = DateTime::parse_from_rfc3339(&effective)
            .map_err(|_| Error::InvalidSnapshot(format!("{effective:?} is not an effective date")))?
            .date_naive();

        break (version, effective_date, has_children);
    };

    let mut airport_heliports = Vec::new();
    let mut runways = Vec::new();
    let mut runway_directions = Vec::new();
    let mut runway_declared_distances = Vec::new();
    let mut designated_points = Vec::new();
    let mut vors = Vec::new();
    let mut dmes = Vec::new();
    let mut ndbs = Vec::new();
    let mut tacans = Vec::new();
    let mut airspaces = Vec::new();
    let mut airspace_borders = Vec::new();
    let mut airspace_derived_geometries = Vec::new();
    let mut geographical_borders = Vec::new();
    let mut errors = Vec::new();

    while has_children {
        buf.clear();
        match stream.read_event_into(&mut buf)? {
            Event::Start(element) => match element.local_name().as_ref() {
                "Ahp" => {
                    let ahp = AirportHeliport::read(&mut stream, &element);
                    keep(ahp, &mut airport_heliports, &mut errors)?
                }
                "Rwy" => keep(
                    Runway::read(&mut stream, &element),
                    &mut runways,
                    &mut errors,
                )?,
                "Rdn" => {
                    let rdn = RunwayDirection::read(&mut stream, &element);
                    keep(rdn, &mut runway_directions, &mut errors)?
                }
                "Rdd" => {
                    let rdd = RunwayDeclaredDistance::read(&mut stream, &element);
                    keep(rdd, &mut runway_declared_distances, &mut errors)?
                }
                "Dpn" => {
                    let point = DesignatedPoint::read(&mut stream, &element);
                    keep(point, &mut designated_points, &mut errors)?
                }
                "Vor" => keep(VOR::read(&mut stream, &element), &mut vors, &mut errors)?,
                "Dme" => keep(DME::read(&mut stream, &element), &mut dmes, &mut errors)?,
                "Ndb" => keep(NDB::read(&mut stream, &element), &mut ndbs, &mut errors)?,
                "Tcn" => keep(TACAN::read(&mut stream, &element), &mut tacans, &mut errors)?,
                "Ase" => keep(
                    Airspace::read(&mut stream, &element),
                    &mut airspaces,
                    &mut errors,
                )?,
                "Abd" => {
                    let abd = AirspaceBorder::read(&mut stream, &element);
                    keep(abd, &mut airspace_borders, &mut errors)?
                }
                "Adg" => {
                    let adg = AirspaceDerivedGeometry::read(&mut stream, &element);
                    keep(adg, &mut airspace_derived_geometries, &mut errors)?
                }
                "Gbr" => {
                    let gbr = GeographicalBorder::read(&mut stream, &element);
                    keep(gbr, &mut geographical_borders, &mut errors)?
                }
                _ => stream.skip(&element)?,
            },
            Event::End(_) => break,
            Event::Eof => return Err(Error::InvalidXml("OFMX-Snapshot is not closed".to_string())),
            _ => {}
        }
    }

    Ok(Snapshot {
        version,
        effective_date,
        airport_heliports,
        runways,
        runway_directions,
        runway_declared_distances,
        designated_points,
        vors,
        dmes,
        ndbs,
        tacans,
        airspaces,
        airspace_borders,
        airspace_derived_geometries,
        geographical_borders,
        errors,
    })
}

/// Keeps a feature that was read in `features`, or the error of an invalid
/// record in `errors`, and passes on every other error.
fn keep<T>(
    result: Result<T, Error>,
    features: &mut Vec<T>,
    errors: &mut Vec<Error>,
) -> Result<(), Error> {
    match result {
        Ok(feature) => features.push(feature),
        Err(e @ Error::InvalidRecord(_)) => errors.push(e),
        Err(e) => return Err(e),
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(version: &str, content: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <OFMX-Snapshot version="{version}"
                xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
                xsi:noNamespaceSchemaLocation="https://schema.openflightmaps.org/{version}/OFMX-Snapshot.xsd"
                effective="2026-11-22T19:44:36Z" origin="ofmx editor latest"
                created="2026-11-22T19:44:36Z" namespace="210444d1-4576-e92d-0983-4669182a8c04">
                {content}
            </OFMX-Snapshot>"#
        )
    }

    fn designated_point(code_id: &str, geo_lat: &str) -> String {
        format!(
            r#"<Dpn>
                <DpnUid mid="61c46edc-4be3-102a-9deb-4e1560ffec6f" region="EKDK">
                    <codeId>{code_id}</codeId>
                    <geoLat>{geo_lat}</geoLat>
                    <geoLong>012.59888889E</geoLong>
                </DpnUid>
                <codeDatum>WGE</codeDatum>
                <codeType>VFR-MRP</codeType>
                <txtName>{code_id}</txtName>
            </Dpn>"#
        )
    }

    #[test]
    fn reads_version_and_effective_date() {
        for (attribute, version) in [("0.1", Version::V0_1), ("0.2", Version::V0_2)] {
            let snapshot = read_snapshot(snapshot(attribute, "").as_bytes())
                .expect("snapshot should be readable");
            assert_eq!(snapshot.version(), version);
            assert_eq!(
                snapshot.effective_date(),
                NaiveDate::from_ymd_opt(2026, 11, 22).expect("test date should be valid")
            );
        }
    }

    #[test]
    fn rejects_unknown_version() {
        let xml = snapshot("0.3", "");
        assert_eq!(
            read_snapshot(xml.as_bytes()).map(|snapshot| snapshot.version()),
            Err(Error::UnknownVersion("0.3".to_string()))
        );
    }

    #[test]
    fn rejects_other_root_element() {
        let xml = r#"<OFM-AixmPlugin type="airspaceShapeExtension" version="0.1"/>"#;
        assert!(matches!(
            read_snapshot(xml.as_bytes()),
            Err(Error::InvalidSnapshot(_))
        ));
    }

    #[test]
    fn rejects_unclosed_element() {
        let xml = snapshot("0.2", "<Dpn>");
        assert!(matches!(
            read_snapshot(xml.as_bytes()),
            Err(Error::InvalidXml(_))
        ));
    }

    #[test]
    fn collects_valid_records_and_errors_of_invalid_records() {
        let content = [
            "<Org><OrgUid><txtName>EKDK</txtName></OrgUid></Org>",
            &designated_point("BROKEN", "95.0N"),
            &designated_point("TUBORG", "55.71527778N"),
        ]
        .concat();
        let xml = snapshot("0.2", &content);

        let snapshot = read_snapshot(xml.as_bytes()).expect("snapshot should be readable");
        let code_ids: Vec<_> = snapshot
            .designated_points()
            .iter()
            .map(|point| point.dpn_uid.code_id.as_deref())
            .collect();

        assert_eq!(code_ids, [Some("TUBORG")]);
        assert!(matches!(snapshot.errors(), [Error::InvalidRecord(_)]));
    }
}
