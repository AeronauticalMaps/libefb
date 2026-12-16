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

use super::{decimal, name_record_error, read_children, PointUid};
use crate::codes::{code, CodeClassNdb, CodeDatum, CodeTypeVor, UomFreq};
use crate::stream::{owned, Stream};
use crate::Error;

/// A VHF omnidirectional radio range (`Vor`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct VOR {
    /// The code and position of the VOR (`VorUid`).
    pub vor_uid: PointUid,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The name of the VOR (`txtName`).
    pub txt_name: Option<String>,
    /// The `codeType`, e.g. DVOR.
    pub code_type: Option<CodeTypeVor>,
    /// The frequency (`valFreq`) in the unit `uom_freq`.
    pub val_freq: Option<f64>,
    /// The unit of the frequency (`uomFreq`), e.g. MHZ.
    pub uom_freq: Option<UomFreq>,
}

/// A distance measuring equipment (`Dme`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DME {
    /// The code and position of the DME (`DmeUid`).
    pub dme_uid: PointUid,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The VOR the DME is collocated with (`VorUid`).
    pub vor_uid: Option<PointUid>,
    /// The name of the DME (`txtName`).
    pub txt_name: Option<String>,
    /// The channel (`codeChannel`), e.g. 114X.
    pub code_channel: Option<String>,
    /// The VHF frequency paired with the channel (`valGhostFreq`) in the
    /// unit `uom_ghost_freq`.
    pub val_ghost_freq: Option<f64>,
    /// The unit of the ghost frequency (`uomGhostFreq`), e.g. MHZ.
    pub uom_ghost_freq: Option<UomFreq>,
}

/// A non-directional radio beacon (`Ndb`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct NDB {
    /// The code and position of the NDB (`NdbUid`).
    pub ndb_uid: PointUid,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The name of the NDB (`txtName`).
    pub txt_name: Option<String>,
    /// The frequency (`valFreq`) in the unit `uom_freq`.
    pub val_freq: Option<f64>,
    /// The unit of the frequency (`uomFreq`), e.g. KHZ.
    pub uom_freq: Option<UomFreq>,
    /// The `codeClass`, e.g. B for an en-route NDB.
    pub code_class: Option<CodeClassNdb>,
}

/// A tactical air navigation beacon (`Tcn`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct TACAN {
    /// The code and position of the TACAN (`TcnUid`).
    pub tcn_uid: PointUid,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The VOR the TACAN is collocated with (`VorUid`).
    pub vor_uid: Option<PointUid>,
    /// The name of the TACAN (`txtName`).
    pub txt_name: Option<String>,
    /// The channel (`codeChannel`), e.g. 37X.
    pub code_channel: Option<String>,
    /// The VHF frequency paired with the channel (`valGhostFreq`) in the
    /// unit `uom_ghost_freq`.
    pub val_ghost_freq: Option<f64>,
    /// The unit of the ghost frequency (`uomGhostFreq`), e.g. MHZ.
    pub uom_ghost_freq: Option<UomFreq>,
}

impl VOR {
    /// Reads a `Vor` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut vor = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "VorUid" => vor.vor_uid = PointUid::read(stream, child)?,
                "txtName" => vor.txt_name = stream.read_optional_text(child, owned)?,
                "codeType" => vor.code_type = stream.read_optional_text(child, code)?,
                "valFreq" => vor.val_freq = stream.read_optional_text(child, decimal)?,
                "uomFreq" => vor.uom_freq = stream.read_optional_text(child, code)?,
                "codeDatum" => vor.code_datum = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Vor", vor.vor_uid.code_id.as_deref()))?;

        Ok(vor)
    }
}

impl DME {
    /// Reads a `Dme` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut dme = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "DmeUid" => dme.dme_uid = PointUid::read(stream, child)?,
                "VorUid" => dme.vor_uid = Some(PointUid::read(stream, child)?),
                "txtName" => dme.txt_name = stream.read_optional_text(child, owned)?,
                "codeChannel" => dme.code_channel = stream.read_optional_text(child, owned)?,
                "valGhostFreq" => dme.val_ghost_freq = stream.read_optional_text(child, decimal)?,
                "uomGhostFreq" => dme.uom_ghost_freq = stream.read_optional_text(child, code)?,
                "codeDatum" => dme.code_datum = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Dme", dme.dme_uid.code_id.as_deref()))?;

        Ok(dme)
    }
}

impl NDB {
    /// Reads an `Ndb` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut ndb = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "NdbUid" => ndb.ndb_uid = PointUid::read(stream, child)?,
                "txtName" => ndb.txt_name = stream.read_optional_text(child, owned)?,
                "valFreq" => ndb.val_freq = stream.read_optional_text(child, decimal)?,
                "uomFreq" => ndb.uom_freq = stream.read_optional_text(child, code)?,
                "codeClass" => ndb.code_class = stream.read_optional_text(child, code)?,
                "codeDatum" => ndb.code_datum = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Ndb", ndb.ndb_uid.code_id.as_deref()))?;

        Ok(ndb)
    }
}

impl TACAN {
    /// Reads a `Tcn` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut tacan = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "TcnUid" => tacan.tcn_uid = PointUid::read(stream, child)?,
                "VorUid" => tacan.vor_uid = Some(PointUid::read(stream, child)?),
                "txtName" => tacan.txt_name = stream.read_optional_text(child, owned)?,
                "codeChannel" => tacan.code_channel = stream.read_optional_text(child, owned)?,
                "valGhostFreq" => {
                    tacan.val_ghost_freq = stream.read_optional_text(child, decimal)?
                }
                "uomGhostFreq" => tacan.uom_ghost_freq = stream.read_optional_text(child, code)?,
                "codeDatum" => tacan.code_datum = stream.read_optional_text(child, code)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Tcn", tacan.tcn_uid.code_id.as_deref()))?;

        Ok(tacan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // AAL, VJ and KAR of the open flightmaps data of Denmark

    const VOR_AAL: &str = r#"
        <Vor>
            <VorUid mid="a6ecf0ac-b6b5-198c-0ab1-3f650abb2a04" region="EKDK">
                <codeId>AAL</codeId>
                <geoLat>57.10371944N</geoLat>
                <geoLong>009.99557778E</geoLong>
            </VorUid>
            <OrgUid mid="991dd565-213b-0153-9b4a-9b3099aca6e5" region="EKDK">
                <txtName>EKDK</txtName>
            </OrgUid>
            <txtName>AALBORG</txtName>
            <codeType>DVOR</codeType>
            <valFreq>116.700</valFreq>
            <uomFreq>MHZ</uomFreq>
            <codeTypeNorth>MAG</codeTypeNorth>
            <valMagVar>4</valMagVar>
            <dateMagVar>2023</dateMagVar>
            <codeDatum>WGE</codeDatum>
            <valElev>56.8</valElev>
            <uomDistVer>FT</uomDistVer>
            <Vtt>
                <codeWorkHr>H24</codeWorkHr>
            </Vtt>
            <txtRmk>DOC FL 500/100 NM</txtRmk>
        </Vor>"#;

    const DME_AAL: &str = r#"
        <Dme>
            <DmeUid mid="8e3689df-f544-2844-3229-58a617917f8a" region="EKDK">
                <codeId>AAL</codeId>
                <geoLat>57.10371944N</geoLat>
                <geoLong>009.99557778E</geoLong>
            </DmeUid>
            <OrgUid mid="991dd565-213b-0153-9b4a-9b3099aca6e5" region="EKDK">
                <txtName>EKDK</txtName>
            </OrgUid>
            <VorUid mid="a6ecf0ac-b6b5-198c-0ab1-3f650abb2a04" region="EKDK">
                <codeId>AAL</codeId>
                <geoLat>57.10371944N</geoLat>
                <geoLong>009.99557778E</geoLong>
            </VorUid>
            <txtName>AALBORG</txtName>
            <codeChannel>114X</codeChannel>
            <valGhostFreq>116.70</valGhostFreq>
            <uomGhostFreq>MHZ</uomGhostFreq>
            <codeDatum>WGE</codeDatum>
            <valElev>56.8</valElev>
            <uomDistVer>FT</uomDistVer>
        </Dme>"#;

    const NDB_VJ: &str = r#"
        <Ndb>
            <NdbUid mid="7dd2448d-8151-5a56-80d4-382106b0545e" region="EKDK">
                <codeId>VJ</codeId>
                <geoLat>55.98905833N</geoLat>
                <geoLong>008.42443611E</geoLong>
            </NdbUid>
            <OrgUid mid="991dd565-213b-0153-9b4a-9b3099aca6e5" region="EKDK">
                <txtName>EKDK</txtName>
            </OrgUid>
            <txtName>STAUNING</txtName>
            <valFreq>328</valFreq>
            <uomFreq>KHZ</uomFreq>
            <codeDatum>WGE</codeDatum>
            <valElev>76.1</valElev>
            <uomDistVer>FT</uomDistVer>
        </Ndb>"#;

    const TACAN_KAR: &str = r#"
        <Tcn>
            <TcnUid mid="90e4c68b-a30d-3d3f-e3ad-3b03eb6e890b" region="EKDK">
                <codeId>KAR</codeId>
                <geoLat>56.29667500N</geoLat>
                <geoLong>009.00859722E</geoLong>
            </TcnUid>
            <OrgUid mid="991dd565-213b-0153-9b4a-9b3099aca6e5" region="EKDK">
                <txtName>EKDK</txtName>
            </OrgUid>
            <txtName>KARUP</txtName>
            <codeChannel>37X</codeChannel>
            <valGhostFreq>110.00</valGhostFreq>
            <uomGhostFreq>MHZ</uomGhostFreq>
            <codeDatum>WGE</codeDatum>
            <valElev>172.8</valElev>
            <uomDistVer>FT</uomDistVer>
            <txtRmk>DOC FL500/200NM</txtRmk>
        </Tcn>"#;

    fn uid(code_id: &str, geo_lat: f64, geo_long: f64) -> PointUid {
        PointUid {
            code_id: Some(code_id.to_string()),
            geo_lat: Some(geo_lat),
            geo_long: Some(geo_long),
        }
    }

    #[test]
    fn reads_vor() {
        assert_eq!(
            read(VOR_AAL, VOR::read),
            Ok(VOR {
                vor_uid: uid("AAL", 57.10371944, 9.99557778),
                code_datum: Some(CodeDatum::WGE),
                txt_name: Some("AALBORG".to_string()),
                code_type: Some(CodeTypeVor::DVOR),
                val_freq: Some(116.7),
                uom_freq: Some(UomFreq::MHZ),
            })
        );
    }

    #[test]
    fn reads_dme_with_its_vor() {
        let aal = uid("AAL", 57.10371944, 9.99557778);

        assert_eq!(
            read(DME_AAL, DME::read),
            Ok(DME {
                dme_uid: aal.clone(),
                code_datum: Some(CodeDatum::WGE),
                vor_uid: Some(aal),
                txt_name: Some("AALBORG".to_string()),
                code_channel: Some("114X".to_string()),
                val_ghost_freq: Some(116.7),
                uom_ghost_freq: Some(UomFreq::MHZ),
            })
        );
    }

    #[test]
    fn reads_ndb() {
        assert_eq!(
            read(NDB_VJ, NDB::read),
            Ok(NDB {
                ndb_uid: uid("VJ", 55.98905833, 8.42443611),
                code_datum: Some(CodeDatum::WGE),
                txt_name: Some("STAUNING".to_string()),
                val_freq: Some(328.0),
                uom_freq: Some(UomFreq::KHZ),
                code_class: None,
            })
        );
    }

    #[test]
    fn reads_tacan() {
        assert_eq!(
            read(TACAN_KAR, TACAN::read),
            Ok(TACAN {
                tcn_uid: uid("KAR", 56.296675, 9.00859722),
                code_datum: Some(CodeDatum::WGE),
                vor_uid: None,
                txt_name: Some("KARUP".to_string()),
                code_channel: Some("37X".to_string()),
                val_ghost_freq: Some(110.0),
                uom_ghost_freq: Some(UomFreq::MHZ),
            })
        );
    }

    #[test]
    fn names_navaid_in_record_error() {
        let xml = VOR_AAL.replace(">116.700<", ">high<");
        let Err(Error::InvalidRecord(message)) = read(&xml, VOR::read) else {
            panic!("VOR with invalid frequency should be an invalid record");
        };
        assert!(message.starts_with("Vor AAL:"), "{message}");
    }
}
