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

use log::{debug, info, trace, warn};

use arinc424;

use crate::error::Error;
use crate::nd::*;

mod airspace;
mod fields;
mod records;

use airspace::AirspaceBuilder;

/// Adds the text without its padding, unless it is blank.
fn add_remark(builder: &mut NavigationDataBuilder, text: &str) {
    let remark = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !remark.is_empty() {
        builder.add_remark(remark);
    }
}

impl NavigationData {
    /// Creates navigation data from an ARINC 424 string that is written in the
    /// `version`.
    pub fn try_from_arinc424(data: &[u8], version: A424Version) -> Result<Self, Error> {
        info!(
            "loading navigation data from ARINC 424 ({} bytes)",
            data.len()
        );

        let mut builder = NavigationData::builder();
        let mut airspace: Option<AirspaceBuilder> = None;
        let mut cycle: Option<AiracCycle> = None;
        let mut contact: Option<Contact> = None;
        let mut counts = (0u32, 0u32, 0u32, 0u32);

        for (kind, raw) in arinc424::records::Records::new(data, version) {
            if let Err(e) = || -> Result<(), arinc424::Error> {
                match kind {
                    arinc424::records::RecordKind::Header => match &raw.bytes()[3..5] {
                        b"01" => {
                            let record = arinc424::records::Header1::try_from(raw)?;
                            let supplier = record.data_supplier_ident.as_str().trim_start();
                            if !supplier.is_empty() {
                                contact = Some(Contact {
                                    name: Some(supplier.to_string()),
                                    ..Default::default()
                                });
                            }
                            cycle = Some(record.cycle_date.try_into()?);
                        }
                        b"02" => {
                            let record = arinc424::records::Header2::try_from(raw)?;
                            // the text can run from one field into the next
                            let text: String =
                                [record.supplier_text_field, record.descriptive_text]
                                    .iter()
                                    .flatten()
                                    .map(|field| field.as_raw_str())
                                    .collect();
                            add_remark(&mut builder, &text);
                        }
                        _ => {
                            let record = arinc424::records::AdditionalHeader::try_from(raw)?;
                            if let Some(text) = record.text {
                                add_remark(&mut builder, text.as_str());
                            }
                        }
                    },

                    arinc424::records::RecordKind::Waypoint => {
                        let record = arinc424::records::Waypoint::try_from(raw)?;
                        let wp = Waypoint::try_from(record)?;
                        trace!("loaded waypoint {}", wp.fix_ident);
                        builder.add_waypoint(wp);
                        counts.0 += 1;
                    }

                    arinc424::records::RecordKind::Airport => {
                        let record = arinc424::records::Airport::try_from(raw)?;
                        let arpt = Airport::try_from(record)?;
                        trace!("loaded airport {}", arpt.icao_ident);
                        builder.add_airport(arpt);
                        counts.1 += 1;
                    }

                    arinc424::records::RecordKind::Runway => {
                        let record = arinc424::records::Runway::try_from(raw)?;
                        let ident = record.arpt_ident.to_string();
                        let rwy = Runway::try_from(record)?;
                        trace!("loaded runway {} at {}", rwy.designator, ident);
                        builder.add_runway(ident, rwy);
                        counts.2 += 1;
                    }

                    arinc424::records::RecordKind::ControlledAirspace => {
                        let record = arinc424::records::ControlledAirspace::try_from(raw)?;
                        let return_to_origin = record.bdry_via.return_to_origin;
                        airspace
                            .get_or_insert_default()
                            .add_controlled_record(record)?;

                        if return_to_origin {
                            let arsp = airspace
                                .take()
                                .expect("there should be an airspace at this point")
                                .build()?;

                            trace!("loaded airspace {}", arsp.name);
                            builder.add_airspace(arsp);
                            counts.3 += 1;
                        }
                    }

                    arinc424::records::RecordKind::RestrictiveAirspace => {
                        let record = arinc424::records::RestrictiveAirspace::try_from(raw)?;
                        let return_to_origin = record.bdry_via.return_to_origin;
                        airspace
                            .get_or_insert_default()
                            .add_restrictive_record(record)?;

                        if return_to_origin {
                            let arsp = airspace
                                .take()
                                .expect("there should be an airspace at this point")
                                .build()?;

                            trace!("loaded airspace {}", arsp.name);
                            builder.add_airspace(arsp);
                            counts.3 += 1;
                        }
                    }
                }

                Ok(())
            }() {
                warn!("skip record: {}", e);
                builder.add_error(Error::InvalidA424 {
                    record: raw.bytes().to_vec(),
                    error: e,
                });
            }
        }

        let nd = builder
            .with_source(data)
            .with_format(SourceFormat::A424(version))
            .with_cycle(cycle)
            .with_contact(contact)
            .build();

        debug!(
            "ARINC 424 loading complete: {} waypoints, {} airports, {} runways, {} airspaces",
            counts.0, counts.1, counts.2, counts.3
        );

        if !nd.errors().is_empty() {
            warn!("ARINC 424 loading produced {} error(s)", nd.errors().len());
        }

        if let Some(cycle) = nd.cycle() {
            debug!("AIRAC cycle: {:?}", cycle);
        }

        Ok(nd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_runway_gradient_of_a424_18() {
        // the runway has the gradient +0450 of the example in 5.212
        const RECORDS: &[u8] = br#"
SUSAP KJFKK6AJFK     0     145YHN40382374W073464329W013000013         1800018000C    MNAR    JOHN F KENNEDY INTL           300671912
SUSAP KJFKK6GRW04L   0120790440 N40372318W073470505+0450    -0028300012046057200IIHIQ1                                     305541709
"#;

        let nd = NavigationData::try_from_arinc424(RECORDS, A424Version::V18)
            .expect("records should be valid");

        assert!(nd.errors().is_empty());
        assert_eq!(
            nd.source_format(),
            Some(SourceFormat::A424(A424Version::V18))
        );
        match nd.find("KJFK") {
            Some(NavAid::Airport(arpt)) => assert_eq!(arpt.runways[0].slope, Some(0.45)),
            _ => panic!("KJFK should be found"),
        }
    }
}
