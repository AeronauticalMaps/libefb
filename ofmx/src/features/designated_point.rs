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

use super::{name_record_error, read_children, AhpUid, PointUid};
use crate::codes::{code, CodeDatum, CodeTypeDesigPt};
use crate::stream::{owned, Stream};
use crate::Error;

/// A designated point (`Dpn`), e.g. a VFR reporting point.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DesignatedPoint {
    /// The code and position of the point (`DpnUid`).
    pub dpn_uid: PointUid,
    /// The geodetic datum of the position (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The aerodrome the point is associated with (`AhpUidAssoc`), e.g.
    /// EKCH.
    pub ahp_uid_assoc: Option<AhpUid>,
    /// The `codeType`, e.g. VFR-MRP.
    pub code_type: Option<CodeTypeDesigPt>,
    /// The name of the point (`txtName`).
    pub txt_name: Option<String>,
}

impl DesignatedPoint {
    /// Reads a `Dpn` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut point = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "DpnUid" => point.dpn_uid = PointUid::read(stream, child)?,
                "AhpUidAssoc" => point.ahp_uid_assoc = Some(AhpUid::read(stream, child)?),
                "codeDatum" => point.code_datum = stream.read_optional_text(child, code)?,
                "codeType" => point.code_type = stream.read_optional_text(child, code)?,
                "txtName" => point.txt_name = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Dpn", point.dpn_uid.code_id.as_deref()))?;

        Ok(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // EKCH TUBORG of the open flightmaps data of Denmark
    const TUBORG: &str = r#"
        <Dpn>
            <DpnUid mid="61c46edc-4be3-102a-9deb-4e1560ffec6f" region="EKDK">
                <codeId>TUBORG</codeId>
                <geoLat>55.71527778N</geoLat>
                <geoLong>012.59888889E</geoLong>
            </DpnUid>
            <AhpUidAssoc mid="07f5b2bc-3843-9eff-1f9d-1b43a20d68d0" region="EKDK">
                <codeId>EKCH</codeId>
            </AhpUidAssoc>
            <codeDatum>WGE</codeDatum>
            <codeType>VFR-MRP</codeType>
            <txtName>TUBORG</txtName>
        </Dpn>"#;

    #[test]
    fn reads_designated_point() {
        assert_eq!(
            read(TUBORG, DesignatedPoint::read),
            Ok(DesignatedPoint {
                dpn_uid: PointUid {
                    code_id: Some("TUBORG".to_string()),
                    geo_lat: Some(55.71527778),
                    geo_long: Some(12.59888889),
                },
                code_datum: Some(CodeDatum::WGE),
                ahp_uid_assoc: Some(AhpUid {
                    code_id: Some("EKCH".to_string()),
                }),
                code_type: Some(CodeTypeDesigPt::VFR_MRP),
                txt_name: Some("TUBORG".to_string()),
            })
        );
    }

    #[test]
    fn keeps_other_datum_than_wgs84() {
        let xml = TUBORG.replace(">WGE<", ">EUS<");
        let datum = read(&xml, DesignatedPoint::read).map(|point| point.code_datum);
        assert_eq!(datum, Ok(Some(CodeDatum::EUS)));
    }

    #[test]
    fn rejects_implausible_latitude() {
        let xml = TUBORG.replace("55.71527778N", "95.71527778N");
        assert!(matches!(
            read(&xml, DesignatedPoint::read),
            Err(Error::InvalidRecord(_))
        ));
    }
}
