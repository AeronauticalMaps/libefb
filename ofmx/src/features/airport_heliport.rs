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

use super::{decimal, geo_lat, geo_long, name_record_error, read_children};
use crate::codes::{code, CodeDatum, CodeTypeAdHp, UomElev};
use crate::stream::{owned, Stream};
use crate::Error;

/// The UID of an aerodrome or heliport (`AhpUid`).
#[derive(Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct AhpUid {
    /// The coded identifier (`codeId`): the ICAO location indicator,
    /// the IATA code or a generated code, as `codeIdAdHp` defines it.
    pub code_id: Option<String>,
}

impl AhpUid {
    /// Reads the UID `element`, e.g. an `AhpUid` or `AhpUidAssoc`, up to
    /// its end tag. The start tag must be the last event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "codeId" => uid.code_id = stream.read_optional_text(child, owned)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }
}

/// An aerodrome or heliport (`Ahp`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AirportHeliport {
    /// The UID of the aerodrome (`AhpUid`).
    pub ahp_uid: AhpUid,
    /// The name of the aerodrome (`txtName`).
    pub txt_name: Option<String>,
    /// The four letter ICAO location indicator (`codeIcao`), e.g. EKCH.
    pub code_icao: Option<String>,
    /// The three letter IATA designator (`codeIata`), e.g. CPH.
    pub code_iata: Option<String>,
    /// The `codeType`, e.g. AD.
    pub code_type: Option<CodeTypeAdHp>,
    /// The latitude of the reference point in degrees, north positive
    /// (`geoLat`).
    pub geo_lat: Option<f64>,
    /// The longitude of the reference point in degrees, east positive
    /// (`geoLong`).
    pub geo_long: Option<f64>,
    /// The geodetic datum of the reference point (`codeDatum`), e.g. WGE.
    pub code_datum: Option<CodeDatum>,
    /// The elevation (`valElev`) in the unit `uom_dist_ver`.
    pub val_elev: Option<f64>,
    /// The unit of the elevation (`uomDistVer`), e.g. FT.
    pub uom_dist_ver: Option<UomElev>,
    /// The magnetic variation in degrees (`valMagVar`), east positive.
    pub val_mag_var: Option<f64>,
}

impl AirportHeliport {
    /// Reads an `Ahp` up to its end tag. The start tag must be the last
    /// event read.
    pub(crate) fn read<R: BufRead>(
        stream: &mut Stream<R>,
        element: &BytesStart,
    ) -> Result<Self, Error> {
        let mut ahp = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "AhpUid" => ahp.ahp_uid = AhpUid::read(stream, child)?,
                "txtName" => ahp.txt_name = stream.read_optional_text(child, owned)?,
                "codeIcao" => ahp.code_icao = stream.read_optional_text(child, owned)?,
                "codeIata" => ahp.code_iata = stream.read_optional_text(child, owned)?,
                "codeType" => ahp.code_type = stream.read_optional_text(child, code)?,
                "geoLat" => ahp.geo_lat = stream.read_optional_text(child, geo_lat)?,
                "geoLong" => ahp.geo_long = stream.read_optional_text(child, geo_long)?,
                "codeDatum" => ahp.code_datum = stream.read_optional_text(child, code)?,
                "valElev" => ahp.val_elev = stream.read_optional_text(child, decimal)?,
                "uomDistVer" => ahp.uom_dist_ver = stream.read_optional_text(child, code)?,
                "valMagVar" => ahp.val_mag_var = stream.read_optional_text(child, decimal)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })
        .map_err(|e| name_record_error(e, "Ahp", ahp.ahp_uid.code_id.as_deref()))?;

        Ok(ahp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::read;

    // EKAH of the open flightmaps data of Denmark
    const EKAH: &str = r#"
        <Ahp><AhpUid mid="aaada6ab-52f6-4ed3-f7da-072f199821d2" region="EKDK">
            <codeId>EKAH</codeId>
          </AhpUid><OrgUid mid="991dd565-213b-0153-9b4a-9b3099aca6e5" region="EKDK">
            <txtName>EKDK</txtName>
          </OrgUid><txtName>AARHUS</txtName><codeIcao>EKAH</codeIcao><codeIata>AAR</codeIata><codeType>AD</codeType>
          <geoLat>56.30001667N</geoLat>
          <geoLong>010.61900833E</geoLong>
          <codeDatum>WGE</codeDatum>
          <valElev>82</valElev>
          <uomDistVer>FT</uomDistVer>
          <txtNameCitySer>AARHUS</txtNameCitySer>
          <valMagVar>1.8</valMagVar>
          <dateMagVar>2010</dateMagVar>
          <valMagVarChg>10</valMagVarChg>
          <valRefT>19.6</valRefT>
          <uomRefT>C</uomRefT>
          <txtNameAdmin>Aarhus Airport A/S
Ny Lufthavnsvej 24
DK-8560 Kolind</txtNameAdmin>
          <uomTransitionAlt>FT</uomTransitionAlt>
        </Ahp>"#;

    #[test]
    fn reads_airport_heliport() {
        assert_eq!(
            read(EKAH, AirportHeliport::read),
            Ok(AirportHeliport {
                ahp_uid: AhpUid {
                    code_id: Some("EKAH".to_string()),
                },
                txt_name: Some("AARHUS".to_string()),
                code_icao: Some("EKAH".to_string()),
                code_iata: Some("AAR".to_string()),
                code_type: Some(CodeTypeAdHp::AD),
                geo_lat: Some(56.30001667),
                geo_long: Some(10.61900833),
                code_datum: Some(CodeDatum::WGE),
                val_elev: Some(82.0),
                uom_dist_ver: Some(UomElev::FT),
                val_mag_var: Some(1.8),
            })
        );
    }

    #[test]
    fn names_airport_heliport_in_record_error() {
        let xml = EKAH.replace(">82<", ">high<");
        let Err(Error::InvalidRecord(message)) = read(&xml, AirportHeliport::read) else {
            panic!("aerodrome with invalid elevation should be an invalid record");
        };
        assert!(message.starts_with("Ahp EKAH:"), "{message}");
    }
}
