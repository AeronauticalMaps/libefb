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

use super::{decimal, name_record_error, read_children, AhpUid};
use crate::codes::{code, CodeCompositionSfc, CodeDayPeriod, CodeTypeDeclDistRwy, UomDistHorz};
use crate::stream::{owned, Stream};
use crate::Error;

/////////////////////////////////////////////////////////////////////////////
// UIDs
/////////////////////////////////////////////////////////////////////////////

/// The UID of a runway (`RwyUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct RwyUid {
    /// The aerodrome the runway belongs to (`AhpUid`).
    pub ahp_uid: AhpUid,
    /// The designator of both directions (`txtDesig`), e.g. 10R/28L.
    pub txt_desig: Option<String>,
}

/// The UID of a runway direction (`RdnUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct RdnUid {
    /// The runway the direction belongs to (`RwyUid`).
    pub rwy_uid: RwyUid,
    /// The designator of the direction (`txtDesig`), e.g. 10R.
    pub txt_desig: Option<String>,
}

/// The UID of a declared distance of a runway direction (`RddUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct RddUid {
    /// The runway direction the distance is declared for (`RdnUid`).
    pub rdn_uid: RdnUid,
    /// The `codeType`, e.g. TORA.
    pub code_type: Option<CodeTypeDeclDistRwy>,
    /// The period of the day the distance applies to (`codeDayPeriod`),
    /// e.g. A for day and night.
    pub code_day_period: Option<CodeDayPeriod>,
}

impl RwyUid {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AhpUid" => uid.ahp_uid = AhpUid::read(stream, child)?,
                "txtDesig" => uid.txt_desig = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }

    /// Names the runway in a record error, e.g. "EKAH 10R/28L".
    fn name(&self) -> String {
        format!(
            "{} {}",
            self.ahp_uid.code_id.as_deref().unwrap_or_default(),
            self.txt_desig.as_deref().unwrap_or_default()
        )
    }
}

impl RdnUid {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "RwyUid" => uid.rwy_uid = RwyUid::read(stream, child)?,
                "txtDesig" => uid.txt_desig = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }

    /// Names the runway direction in a record error, e.g. "EKAH 10R".
    fn name(&self) -> String {
        format!(
            "{} {}",
            self.rwy_uid.ahp_uid.code_id.as_deref().unwrap_or_default(),
            self.txt_desig.as_deref().unwrap_or_default()
        )
    }
}

impl RddUid {
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "RdnUid" => uid.rdn_uid = RdnUid::read(stream, child)?,
                "codeType" => uid.code_type = stream.read_optional_text(child, code)?,
                "codeDayPeriod" => uid.code_day_period = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }
}

/////////////////////////////////////////////////////////////////////////////
// Features
/////////////////////////////////////////////////////////////////////////////

/// A runway (`Rwy`) with both of its directions.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Runway {
    /// The UID of the runway (`RwyUid`).
    pub rwy_uid: RwyUid,
    /// The length (`valLen`) in the unit `uom_dim_rwy`.
    pub val_len: Option<f64>,
    /// The unit of the length (`uomDimRwy`), e.g. M.
    pub uom_dim_rwy: Option<UomDistHorz>,
    /// The composition of the surface (`codeComposition`), e.g. ASPH.
    pub code_composition: Option<CodeCompositionSfc>,
}

/// A direction of a runway (`Rdn`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct RunwayDirection {
    /// The UID of the direction (`RdnUid`).
    pub rdn_uid: RdnUid,
    /// The true bearing in degrees (`valTrueBrg`).
    pub val_true_brg: Option<f64>,
    /// The magnetic bearing in degrees (`valMagBrg`).
    pub val_mag_brg: Option<f64>,
}

/// A declared distance of a runway direction (`Rdd`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct RunwayDeclaredDistance {
    /// The UID of the declared distance (`RddUid`), which names its type.
    pub rdd_uid: RddUid,
    /// The distance (`valDist`) in the unit `uom_dist`.
    pub val_dist: Option<f64>,
    /// The unit of the distance (`uomDist`), e.g. M.
    pub uom_dist: Option<UomDistHorz>,
}

impl Runway {
    /// Reads a `Rwy` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut rwy = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "RwyUid" => rwy.rwy_uid = RwyUid::read(stream, child)?,
                "valLen" => rwy.val_len = stream.read_optional_text(child, decimal)?,
                "uomDimRwy" => rwy.uom_dim_rwy = stream.read_optional_text(child, code)?,
                "codeComposition" => {
                    rwy.code_composition = stream.read_optional_text(child, code)?
                }
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Rwy", Some(&rwy.rwy_uid.name())))?;

        Ok(rwy)
    }
}

impl RunwayDirection {
    /// Reads a `Rdn` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut rdn = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "RdnUid" => rdn.rdn_uid = RdnUid::read(stream, child)?,
                "valTrueBrg" => rdn.val_true_brg = stream.read_optional_text(child, decimal)?,
                "valMagBrg" => rdn.val_mag_brg = stream.read_optional_text(child, decimal)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Rdn", Some(&rdn.rdn_uid.name())))?;

        Ok(rdn)
    }
}

impl RunwayDeclaredDistance {
    /// Reads a `Rdd` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut rdd = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "RddUid" => rdd.rdd_uid = RddUid::read(stream, child)?,
                "valDist" => rdd.val_dist = stream.read_optional_text(child, decimal)?,
                "uomDist" => rdd.uom_dist = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Rdd", Some(&rdd.rdd_uid.rdn_uid.name())))?;

        Ok(rdd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // EKAH 10R/28L of the open flightmaps data of Denmark

    const RWY_EKAH_10R: &str = r#"
        <Rwy>
            <RwyUid mid="550a0a17-68b5-5329-6b42-6efe2826f2df">
                <AhpUid mid="aaada6ab-52f6-4ed3-f7da-072f199821d2" region="EKDK">
                    <codeId>EKAH</codeId>
                </AhpUid>
                <txtDesig>10R/28L</txtDesig>
            </RwyUid>
            <valLen>2704</valLen>
            <valWid>45</valWid>
            <uomDimRwy>M</uomDimRwy>
            <codeComposition>ASPH</codeComposition>
            <codePreparation>PAVED</codePreparation>
            <valPcnClass>76</valPcnClass>
            <codePcnPavementType>R</codePcnPavementType>
            <codePcnPavementSubgrade>B</codePcnPavementSubgrade>
            <codePcnMaxTirePressure>X</codePcnMaxTirePressure>
            <codePcnEvalMethod>U</codePcnEvalMethod>
            <valLenStrip>0</valLenStrip>
            <valWidStrip>0</valWidStrip>
            <uomDimStrip>M</uomDimStrip>
        </Rwy>"#;

    const RDN_EKAH_10R: &str = r#"
        <Rdn>
            <RdnUid mid="f372aaa0-40bf-7bd2-e05a-a504439987d4">
                <RwyUid mid="550a0a17-68b5-5329-6b42-6efe2826f2df">
                    <AhpUid mid="aaada6ab-52f6-4ed3-f7da-072f199821d2" region="EKDK">
                        <codeId>EKAH</codeId>
                    </AhpUid>
                    <txtDesig>10R/28L</txtDesig>
                </RwyUid>
                <txtDesig>10R</txtDesig>
            </RdnUid>
            <geoLat>56.30549167N</geoLat>
            <geoLong>010.59756667E</geoLong>
            <valTrueBrg>100</valTrueBrg>
            <valMagBrg>099</valMagBrg>
        </Rdn>"#;

    const RDD_EKAH_10R_TORA: &str = r#"
        <Rdd>
            <RddUid mid="2f4ad075-e2a1-db66-2339-4cc9c83f2fc1">
                <RdnUid mid="f372aaa0-40bf-7bd2-e05a-a504439987d4">
                    <RwyUid mid="550a0a17-68b5-5329-6b42-6efe2826f2df">
                        <AhpUid mid="aaada6ab-52f6-4ed3-f7da-072f199821d2" region="EKDK">
                            <codeId>EKAH</codeId>
                        </AhpUid>
                        <txtDesig>10R/28L</txtDesig>
                    </RwyUid>
                    <txtDesig>10R</txtDesig>
                </RdnUid>
                <codeType>TORA</codeType>
                <codeDayPeriod>A</codeDayPeriod>
            </RddUid>
            <valDist>2704</valDist>
            <uomDist>M</uomDist>
        </Rdd>"#;

    fn rwy_ekah_10r() -> RwyUid {
        RwyUid {
            ahp_uid: AhpUid {
                code_id: Some("EKAH".to_string()),
            },
            txt_desig: Some("10R/28L".to_string()),
        }
    }

    fn rdn_ekah_10r() -> RdnUid {
        RdnUid {
            rwy_uid: rwy_ekah_10r(),
            txt_desig: Some("10R".to_string()),
        }
    }

    #[test]
    fn reads_runway() {
        assert_eq!(
            read(RWY_EKAH_10R, Runway::read),
            Ok(Runway {
                rwy_uid: rwy_ekah_10r(),
                val_len: Some(2704.0),
                uom_dim_rwy: Some(UomDistHorz::M),
                code_composition: Some(CodeCompositionSfc::ASPH),
            })
        );
    }

    #[test]
    fn reads_runway_direction() {
        assert_eq!(
            read(RDN_EKAH_10R, RunwayDirection::read),
            Ok(RunwayDirection {
                rdn_uid: rdn_ekah_10r(),
                val_true_brg: Some(100.0),
                val_mag_brg: Some(99.0),
            })
        );
    }

    #[test]
    fn reads_declared_distance() {
        assert_eq!(
            read(RDD_EKAH_10R_TORA, RunwayDeclaredDistance::read),
            Ok(RunwayDeclaredDistance {
                rdd_uid: RddUid {
                    rdn_uid: rdn_ekah_10r(),
                    code_type: Some(CodeTypeDeclDistRwy::TORA),
                    code_day_period: Some(CodeDayPeriod::A),
                },
                val_dist: Some(2704.0),
                uom_dist: Some(UomDistHorz::M),
            })
        );
    }

    #[test]
    fn names_runway_direction_in_record_error() {
        let xml = RDN_EKAH_10R.replace(">099<", ">east<");
        let Err(Error::InvalidRecord(message)) = read(&xml, RunwayDirection::read) else {
            panic!("runway direction with invalid bearing should be an invalid record");
        };
        assert!(message.starts_with("Rdn EKAH 10R:"), "{message}");
    }
}
