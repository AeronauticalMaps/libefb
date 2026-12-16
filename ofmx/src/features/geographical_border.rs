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

use std::io::BufRead;

use quick_xml::events::BytesStart;

use super::{geo_lat, geo_long, name_record_error, read_children};
use crate::codes::{code, CodeDatum, CodeTypeBorderVertex};
use crate::stream::{owned, Stream};
use crate::Error;

/// The UID of a geographical border (`GbrUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct GbrUid {
    /// The name of the border (`txtName`), e.g. DENMARK_SWEDEN.
    pub txt_name: Option<String>,
}

/// A geographical border (`Gbr`), e.g. between two states, which the
/// borders of airspaces may follow.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct GeographicalBorder {
    /// The UID of the border (`GbrUid`).
    pub gbr_uid: GbrUid,
    /// The vertices of the open line in the order they are drawn (`Gbv`).
    pub gbv: Vec<GeographicalBorderVertex>,
}

/// A vertex of a geographical border (`Gbv`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct GeographicalBorderVertex {
    /// The path to the next vertex (`codeType`), e.g. GRC.
    pub code_type: Option<CodeTypeBorderVertex>,
    /// The latitude in degrees, north positive (`geoLat`).
    pub geo_lat: Option<f64>,
    /// The longitude in degrees, east positive (`geoLong`).
    pub geo_long: Option<f64>,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
}

impl GbrUid {
    /// Reads a `GbrUid` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "txtName" => uid.txt_name = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }
}

impl GeographicalBorder {
    /// Reads a `Gbr` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut gbr = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "GbrUid" => gbr.gbr_uid = GbrUid::read(stream, child)?,
                "Gbv" => gbr.gbv.push(GeographicalBorderVertex::read(stream, child)?),
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Gbr", gbr.gbr_uid.txt_name.as_deref()))?;

        Ok(gbr)
    }
}

impl GeographicalBorderVertex {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut vertex = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "codeType" => vertex.code_type = stream.read_optional_text(child, code)?,
                "geoLat" => vertex.geo_lat = stream.read_optional_text(child, geo_lat)?,
                "geoLong" => vertex.geo_long = stream.read_optional_text(child, geo_long)?,
                "codeDatum" => vertex.code_datum = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(vertex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // the first two and the last vertex of DENMARK_SWEDEN of the open
    // flightmaps data of Denmark
    const DENMARK_SWEDEN: &str = r#"
        <Gbr>
            <GbrUid mid="d579a31a-e88d-d586-12e7-470c68b18715">
                <txtName>DENMARK_SWEDEN</txtName>
            </GbrUid>
            <codeType />
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>58.50000000N</geoLat>
                <geoLong>010.50000000E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>GRC</codeType>
                <geoLat>56.21472222N</geoLat>
                <geoLong>012.36805556E</geoLong>
                <codeDatum>WGC</codeDatum>
            </Gbv>
            <Gbv>
                <codeType>END</codeType>
                <geoLat>54.91666667N</geoLat>
                <geoLong>012.85000000E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Gbv>
        </Gbr>"#;

    fn vertex(
        code_type: CodeTypeBorderVertex,
        geo_lat: f64,
        geo_long: f64,
        code_datum: CodeDatum,
    ) -> GeographicalBorderVertex {
        GeographicalBorderVertex {
            code_type: Some(code_type),
            geo_lat: Some(geo_lat),
            geo_long: Some(geo_long),
            code_datum: Some(code_datum),
        }
    }

    #[test]
    fn reads_geographical_border() {
        assert_eq!(
            read(DENMARK_SWEDEN, GeographicalBorder::read),
            Ok(GeographicalBorder {
                gbr_uid: GbrUid {
                    txt_name: Some("DENMARK_SWEDEN".to_string()),
                },
                gbv: vec![
                    vertex(CodeTypeBorderVertex::GRC, 58.5, 10.5, CodeDatum::WGE),
                    vertex(
                        CodeTypeBorderVertex::GRC,
                        56.21472222,
                        12.36805556,
                        CodeDatum::WGC
                    ),
                    vertex(
                        CodeTypeBorderVertex::END,
                        54.91666667,
                        12.85,
                        CodeDatum::WGE
                    ),
                ],
            })
        );
    }

    #[test]
    fn rejects_border_with_invalid_vertex() {
        let xml = DENMARK_SWEDEN.replace("56.21472222N", "96.21472222N");
        let Err(Error::InvalidRecord(message)) = read(&xml, GeographicalBorder::read) else {
            panic!("border with invalid vertex should be an invalid record");
        };
        assert!(message.starts_with("Gbr DENMARK_SWEDEN:"), "{message}");
    }
}
