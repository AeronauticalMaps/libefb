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

use std::borrow::Cow;
use std::io::BufRead;

use quick_xml::events::BytesStart;

use super::{decimal, geo_lat, geo_long, name_record_error, read_children, GbrUid};
use crate::codes::{
    code, CodeActivity, CodeClassAs, CodeDatum, CodeDistVer, CodeTypeAirspaceVertex, CodeTypeAs,
    UomDistHorz, UomDistVer,
};
use crate::stream::{attribute, owned, Stream};
use crate::Error;

/// The UID of an airspace (`AseUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct AseUid {
    /// The region the airspace belongs to (`region`), e.g. EKDK.
    pub region: Option<String>,
    /// The `codeType`, e.g. CTR.
    pub code_type: Option<CodeTypeAs>,
    /// The coded identifier (`codeId`), e.g. KASTRUP.
    pub code_id: Option<String>,
    /// The type as the publishing state names it (`txtLocalType`).
    pub txt_local_type: Option<String>,
}

/// An airspace (`Ase`) without its shape, which is the
/// [`AirspaceBorder`] with the same UID or is taken from another airspace
/// by an [`AirspaceDerivedGeometry`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Airspace {
    /// The UID of the airspace (`AseUid`), which names its type.
    pub ase_uid: AseUid,
    /// The name of the airspace (`txtName`).
    pub txt_name: Option<String>,
    /// The `codeClass`, e.g. D.
    pub code_class: Option<CodeClassAs>,
    /// The `codeActivity`, e.g. PARACHUTE.
    pub code_activity: Option<CodeActivity>,
    /// The reference of the upper limit (`codeDistVerUpper`), e.g. ALT.
    pub code_dist_ver_upper: Option<CodeDistVer>,
    /// The upper limit (`valDistVerUpper`) in the unit
    /// `uom_dist_ver_upper`.
    pub val_dist_ver_upper: Option<f64>,
    /// The unit of the upper limit (`uomDistVerUpper`), e.g. FL.
    pub uom_dist_ver_upper: Option<UomDistVer>,
    /// The reference of the lower limit (`codeDistVerLower`), e.g. HEI.
    pub code_dist_ver_lower: Option<CodeDistVer>,
    /// The lower limit (`valDistVerLower`) in the unit
    /// `uom_dist_ver_lower`.
    pub val_dist_ver_lower: Option<f64>,
    /// The unit of the lower limit (`uomDistVerLower`), e.g. FT.
    pub uom_dist_ver_lower: Option<UomDistVer>,
}

/// The border of an airspace (`Abd`), which is either a closed line of
/// vertices or a circle.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AirspaceBorder {
    /// The airspace the border belongs to (`AbdUid/AseUid`).
    pub ase_uid: AseUid,
    /// The vertices in the order they are drawn (`Avx`). The path of the
    /// last vertex leads back to the first.
    pub avx: Vec<AirspaceBorderVertex>,
    /// The circle (`Circle`).
    pub circle: Option<AirspaceCircularVertex>,
}

/// A vertex of an airspace border (`Avx`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AirspaceBorderVertex {
    /// The path to the next vertex (`codeType`), e.g. GRC.
    pub code_type: Option<CodeTypeAirspaceVertex>,
    /// The latitude in degrees, north positive (`geoLat`).
    pub geo_lat: Option<f64>,
    /// The longitude in degrees, east positive (`geoLong`).
    pub geo_long: Option<f64>,
    /// The latitude for the arc to the next vertex (`geoLatArc`), which
    /// is the centre of a CWA or CCA and a point on an ABE.
    pub geo_lat_arc: Option<f64>,
    /// The longitude for the arc to the next vertex (`geoLongArc`).
    pub geo_long_arc: Option<f64>,
    /// The geodetic datum of the vertex and its arc (`codeDatum`), e.g.
    /// WGE.
    pub code_datum: Option<CodeDatum>,
    /// The geographical border an FNT follows to the next vertex
    /// (`GbrUid`).
    pub gbr_uid: Option<GbrUid>,
}

/// A circular airspace border (`Circle`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AirspaceCircularVertex {
    /// The latitude of the centre in degrees, north positive
    /// (`geoLatCen`).
    pub geo_lat_cen: Option<f64>,
    /// The longitude of the centre in degrees, east positive
    /// (`geoLongCen`).
    pub geo_long_cen: Option<f64>,
    /// The geodetic datum of the centre (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The radius (`valRadius`) in the unit `uom_radius`.
    pub val_radius: Option<f64>,
    /// The unit of the radius (`uomRadius`), e.g. NM.
    pub uom_radius: Option<UomDistHorz>,
}

/// The horizontal shape an airspace takes from another (`Adg`), e.g. a
/// CLASS from its CTA.
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct AirspaceDerivedGeometry {
    /// The airspace the shape is for (`AdgUid/AseUid`).
    pub ase_uid: AseUid,
    /// The airspace with the same horizontal extent (`AseUidSameExtent`),
    /// or `None` if the shape is an aggregation of airspaces, which is not
    /// read.
    pub ase_uid_same_extent: Option<AseUid>,
}

impl AseUid {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut uid = Self {
            region: attribute(element, "region")?.map(Cow::into_owned),
            ..Self::default()
        };

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "codeType" => uid.code_type = stream.read_optional_text(child, code)?,
                "codeId" => uid.code_id = stream.read_optional_text(child, owned)?,
                "txtLocalType" => uid.txt_local_type = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }

    /// Reads the `AseUid` within the UID `element`, e.g. an `AbdUid`, up to
    /// the end tag of `element`.
    fn read_within<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut ase_uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AseUid" => ase_uid = Self::read(stream, child)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(ase_uid)
    }

    /// Names the airspace in a record error, e.g. "CTR KASTRUP".
    fn name(&self) -> String {
        format!(
            "{} {}",
            self.code_type.as_ref().map_or("", CodeTypeAs::as_str),
            self.code_id.as_deref().unwrap_or_default()
        )
    }
}

impl Airspace {
    /// Reads an `Ase` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut ase = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AseUid" => ase.ase_uid = AseUid::read(stream, child)?,
                "txtName" => ase.txt_name = stream.read_optional_text(child, owned)?,
                "codeClass" => ase.code_class = stream.read_optional_text(child, code)?,
                "codeActivity" => ase.code_activity = stream.read_optional_text(child, code)?,
                "codeDistVerUpper" => {
                    ase.code_dist_ver_upper = stream.read_optional_text(child, code)?
                }
                "valDistVerUpper" => {
                    ase.val_dist_ver_upper = stream.read_optional_text(child, decimal)?
                }
                "uomDistVerUpper" => {
                    ase.uom_dist_ver_upper = stream.read_optional_text(child, code)?
                }
                "codeDistVerLower" => {
                    ase.code_dist_ver_lower = stream.read_optional_text(child, code)?
                }
                "valDistVerLower" => {
                    ase.val_dist_ver_lower = stream.read_optional_text(child, decimal)?
                }
                "uomDistVerLower" => {
                    ase.uom_dist_ver_lower = stream.read_optional_text(child, code)?
                }
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Ase", Some(&ase.ase_uid.name())))?;

        Ok(ase)
    }
}

impl AirspaceBorder {
    /// Reads an `Abd` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut abd = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AbdUid" => abd.ase_uid = AseUid::read_within(stream, child)?,
                "Avx" => abd.avx.push(AirspaceBorderVertex::read(stream, child)?),
                "Circle" => abd.circle = Some(AirspaceCircularVertex::read(stream, child)?),
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Abd", Some(&abd.ase_uid.name())))?;

        Ok(abd)
    }
}

impl AirspaceBorderVertex {
    // the radius of an arc (valRadiusArc) is not read, since it is an
    // indication only and the centre defines the arc (AICM 4.5,
    // VAL_RADIUS_ARC)
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut vertex = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "GbrUid" => vertex.gbr_uid = Some(GbrUid::read(stream, child)?),
                "codeType" => vertex.code_type = stream.read_optional_text(child, code)?,
                "geoLat" => vertex.geo_lat = stream.read_optional_text(child, geo_lat)?,
                "geoLong" => vertex.geo_long = stream.read_optional_text(child, geo_long)?,
                "codeDatum" => vertex.code_datum = stream.read_optional_text(child, code)?,
                "geoLatArc" => vertex.geo_lat_arc = stream.read_optional_text(child, geo_lat)?,
                "geoLongArc" => vertex.geo_long_arc = stream.read_optional_text(child, geo_long)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(vertex)
    }
}

impl AirspaceCircularVertex {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut circle = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "geoLatCen" => circle.geo_lat_cen = stream.read_optional_text(child, geo_lat)?,
                "geoLongCen" => circle.geo_long_cen = stream.read_optional_text(child, geo_long)?,
                "codeDatum" => circle.code_datum = stream.read_optional_text(child, code)?,
                "valRadius" => circle.val_radius = stream.read_optional_text(child, decimal)?,
                "uomRadius" => circle.uom_radius = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(circle)
    }
}

impl AirspaceDerivedGeometry {
    /// Reads an `Adg` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut adg = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AdgUid" => adg.ase_uid = AseUid::read_within(stream, child)?,
                "AseUidSameExtent" => adg.ase_uid_same_extent = Some(AseUid::read(stream, child)?),
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Adg", Some(&adg.ase_uid.name())))?;

        Ok(adg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // STAUNING FIZ and the CTR of KASTRUP of the open flightmaps data of
    // Denmark, the borders with two of their vertices

    const ASE_STAUNING: &str = r#"
        <Ase>
            <AseUid mid="dac3e9ac-a085-0055-7fd3-da3d1b12d790" region="EKDK">
                <codeType>RMZ</codeType>
                <codeId>B0DC7F075E</codeId>
            </AseUid>
            <txtName>STAUNING FIZ</txtName>
            <txtNameAlt>STAUNING</txtNameAlt>
            <codeClass>G</codeClass>
            <codeDistVerUpper>ALT</codeDistVerUpper>
            <valDistVerUpper>3500</valDistVerUpper>
            <uomDistVerUpper>FT</uomDistVerUpper>
            <codeDistVerLower>HEI</codeDistVerLower>
            <valDistVerLower>0</valDistVerLower>
            <uomDistVerLower>FT</uomDistVerLower>
            <txtRmk>Remarks: Continuous two-way radio communication required in TIZ/RMZ</txtRmk>
        </Ase>"#;

    const ABD_STAUNING: &str = r#"
        <Abd>
            <AbdUid mid="ee5b798e-5ed0-0899-14c2-68ebec6ce1ff">
                <AseUid mid="dac3e9ac-a085-0055-7fd3-da3d1b12d790" region="EKDK">
                    <codeType>RMZ</codeType>
                    <codeId>B0DC7F075E</codeId>
                </AseUid>
            </AbdUid>
            <Avx>
                <codeType>GRC</codeType>
                <geoLat>55.95361111N</geoLat>
                <geoLong>008.54861111E</geoLong>
                <codeDatum>WGE</codeDatum>
            </Avx>
            <Avx>
                <codeType>CWA</codeType>
                <geoLat>55.95777778N</geoLat>
                <geoLong>008.34305556E</geoLong>
                <codeDatum>WGE</codeDatum>
                <geoLatArc>55.99111111N</geoLatArc>
                <geoLongArc>008.34583333E</geoLongArc>
            </Avx>
        </Abd>"#;

    const ABD_KASTRUP: &str = r#"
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
        </Abd>"#;

    // the class C of KØBENHAVN A, which has the extent of the CTA
    const ADG_KOBENHAVN: &str = r#"
        <Adg>
            <AdgUid mid="b415da25-d644-a557-81e9-6cd4f200d0f6">
                <AseUid mid="89488817-f536-3c2c-cd77-1cace222c218" region="EKDK">
                    <codeType>CLASS</codeType>
                    <codeId>9058B3B7E6</codeId>
                </AseUid>
            </AdgUid>
            <AseUidSameExtent mid="a08bdec6-cd00-b6ad-9001-6bf18546594c" region="EKDK">
                <codeType>CTA</codeType>
                <codeId>6186EE9E57</codeId>
            </AseUidSameExtent>
        </Adg>"#;

    // the data of Denmark has no circle, so this one only follows the
    // schema
    const ABD_CIRCLE: &str = r#"
        <Abd>
            <AbdUid>
                <AseUid region="EKDK">
                    <codeType>R</codeType>
                    <codeId>CIRCLE</codeId>
                </AseUid>
            </AbdUid>
            <Circle>
                <geoLatCen>55.5N</geoLatCen>
                <geoLongCen>009.25E</geoLongCen>
                <codeDatum>WGE</codeDatum>
                <valRadius>2.5</valRadius>
                <uomRadius>NM</uomRadius>
            </Circle>
        </Abd>"#;

    fn ase_uid(code_type: CodeTypeAs, code_id: &str) -> AseUid {
        AseUid {
            region: Some("EKDK".to_string()),
            code_type: Some(code_type),
            code_id: Some(code_id.to_string()),
            txt_local_type: None,
        }
    }

    #[test]
    fn reads_airspace() {
        assert_eq!(
            read(ASE_STAUNING, Airspace::read),
            Ok(Airspace {
                ase_uid: ase_uid(CodeTypeAs::RMZ, "B0DC7F075E"),
                txt_name: Some("STAUNING FIZ".to_string()),
                code_class: Some(CodeClassAs::G),
                code_activity: None,
                code_dist_ver_upper: Some(CodeDistVer::ALT),
                val_dist_ver_upper: Some(3500.0),
                uom_dist_ver_upper: Some(UomDistVer::FT),
                code_dist_ver_lower: Some(CodeDistVer::HEI),
                val_dist_ver_lower: Some(0.0),
                uom_dist_ver_lower: Some(UomDistVer::FT),
            })
        );
    }

    #[test]
    fn reads_border_with_arc() {
        assert_eq!(
            read(ABD_STAUNING, AirspaceBorder::read),
            Ok(AirspaceBorder {
                ase_uid: ase_uid(CodeTypeAs::RMZ, "B0DC7F075E"),
                avx: vec![
                    AirspaceBorderVertex {
                        code_type: Some(CodeTypeAirspaceVertex::GRC),
                        geo_lat: Some(55.95361111),
                        geo_long: Some(8.54861111),
                        code_datum: Some(CodeDatum::WGE),
                        ..Default::default()
                    },
                    AirspaceBorderVertex {
                        code_type: Some(CodeTypeAirspaceVertex::CWA),
                        geo_lat: Some(55.95777778),
                        geo_long: Some(8.34305556),
                        geo_lat_arc: Some(55.99111111),
                        geo_long_arc: Some(8.34583333),
                        code_datum: Some(CodeDatum::WGE),
                        gbr_uid: None,
                    },
                ],
                circle: None,
            })
        );
    }

    #[test]
    fn reads_border_along_geographical_border() {
        let abd = read(ABD_KASTRUP, AirspaceBorder::read).expect("border should be readable");

        assert_eq!(abd.ase_uid, ase_uid(CodeTypeAs::CTR, "KASTRUP"));
        assert_eq!(abd.avx[0].code_type, Some(CodeTypeAirspaceVertex::FNT));
        assert_eq!(
            abd.avx[0].gbr_uid,
            Some(GbrUid {
                txt_name: Some("DENMARK_SWEDEN".to_string()),
            })
        );
        assert_eq!(abd.avx[1].gbr_uid, None);
    }

    #[test]
    fn reads_circular_border() {
        assert_eq!(
            read(ABD_CIRCLE, AirspaceBorder::read),
            Ok(AirspaceBorder {
                ase_uid: ase_uid(CodeTypeAs::R, "CIRCLE"),
                avx: Vec::new(),
                circle: Some(AirspaceCircularVertex {
                    geo_lat_cen: Some(55.5),
                    geo_long_cen: Some(9.25),
                    code_datum: Some(CodeDatum::WGE),
                    val_radius: Some(2.5),
                    uom_radius: Some(UomDistHorz::NM),
                }),
            })
        );
    }

    #[test]
    fn reads_derived_geometry_with_same_extent() {
        assert_eq!(
            read(ADG_KOBENHAVN, AirspaceDerivedGeometry::read),
            Ok(AirspaceDerivedGeometry {
                ase_uid: ase_uid(CodeTypeAs::CLASS, "9058B3B7E6"),
                ase_uid_same_extent: Some(ase_uid(CodeTypeAs::CTA, "6186EE9E57")),
            })
        );
    }

    #[test]
    fn rejects_border_with_invalid_vertex() {
        let xml = ABD_KASTRUP.replace("55.61361111N", "95.61361111N");
        let Err(Error::InvalidRecord(message)) = read(&xml, AirspaceBorder::read) else {
            panic!("border with invalid vertex should be an invalid record");
        };
        assert!(message.starts_with("Abd CTR KASTRUP:"), "{message}");
    }
}
