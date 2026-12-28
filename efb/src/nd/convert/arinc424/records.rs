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

use arinc424::{fields, records};

use super::fields::lat_lon_to_point;
use crate::measurements::{Angle, Length};
use crate::nd::*;
use crate::VerticalDistance;

impl<'a> TryFrom<records::Airport<'a>> for Airport {
    type Error = arinc424::Error;

    fn try_from(arpt: records::Airport) -> Result<Self, Self::Error> {
        Ok(Airport {
            icao_ident: arpt.arpt_ident.try_into()?,
            iata_designator: arpt.iata.to_string(),
            name: arpt.airport_name.to_string(),
            coordinate: lat_lon_to_point(arpt.latitude, arpt.longitude)?,
            mag_var: arpt.mag_var.map(Into::into),
            // TODO: Parse elevation and runways.
            elevation: VerticalDistance::Gnd,
            runways: Vec::new(),
            cycle: Some(arpt.cycle.try_into()?),
        })
    }
}

impl<'a> TryFrom<records::Runway<'a>> for Runway {
    type Error = arinc424::Error;

    fn try_from(rwy: records::Runway) -> Result<Self, Self::Error> {
        let length = Length::ft(rwy.runway_length.as_u32()? as f32);

        Ok(Runway {
            designator: rwy.runway_id.designator()?.to_string(),
            bearing: match (rwy.rwy_brg, rwy.threshould_source) {
                // 5.58 states a true bearing by the source
                (fields::RwyBrg::MagneticNorth(deg), Some(fields::Source::BearingInTrue)) => {
                    Angle::t(deg)
                }
                (rwy_brg, _) => rwy_brg.into(),
            },
            length,
            tora: None,
            toda: None,
            lda: None,
            displaced_threshold: rwy
                .dsplcd_thr
                .map(|thr| thr.as_u16())
                .transpose()?
                .map(|ft| Length::ft(f32::from(ft))),
            surface: None,
            slope: rwy.rwy_grad.map(|grad| grad.as_decimal()),
            // FIXME: Use proper elevation!
            elev: VerticalDistance::Gnd,
        })
    }
}

impl<'a> TryFrom<records::Waypoint<'a>> for Waypoint {
    type Error = arinc424::Error;

    fn try_from(wp: records::Waypoint) -> Result<Self, Self::Error> {
        Ok(Waypoint {
            fix_ident: wp.fix_ident.to_string(),
            desc: wp.name_desc.to_string(),
            // TODO change type to enum and add matching
            usage: if wp.waypoint_type.as_bytes() == b"V  " {
                WaypointUsage::VFROnly
            } else {
                WaypointUsage::Unknown
            },
            coordinate: lat_lon_to_point(wp.latitude, wp.longitude)?,
            region: wp.regn_code.into(),
            mag_var: wp.mag_var.map(Into::into),
            territory: wp.icao_code().try_into().ok(),
            cycle: Some(wp.cycle.try_into()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KJFK_RWY_04L: &[u8] = b"SUSAP KJFKK6GRW04L   0120790440 N40372318W073470505         -0028300012046057200IIHIQ1                                     305541709";

    #[test]
    fn converts_displaced_threshold_of_runway() {
        let record = records::Runway::try_from(records::RawRecord::v18(KJFK_RWY_04L))
            .expect("runway should parse");
        let rwy = Runway::try_from(record).expect("runway should convert");

        assert_eq!(rwy.displaced_threshold, Some(Length::ft(460.0)));
        assert_eq!(rwy.lda, None);
        assert_eq!(rwy.lda_or_length(), Length::ft(12079.0 - 460.0));
    }

    #[test]
    fn converts_true_bearing_by_source() {
        let mut data = KJFK_RWY_04L.to_vec();
        data[31] = b'T';

        let bearing = |raw: records::RawRecord| {
            let record = records::Runway::try_from(raw).expect("runway should parse");
            Runway::try_from(record)
                .expect("runway should convert")
                .bearing
        };

        assert_eq!(bearing(records::RawRecord::v23(&data)), Angle::t(44.0));
        assert_eq!(bearing(records::RawRecord::v18(&data)), Angle::m(44.0));
    }
}
