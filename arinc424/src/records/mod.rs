// SPDX-License-Identifier: Apache-2.0
// Copyright 2024, 2026 Joe Pearson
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

mod airport;
mod controlled_airspace;
mod header;
mod restrictive_airspace;
mod runway;
mod waypoint;

pub use airport::Airport;
pub use controlled_airspace::ControlledAirspace;
pub use header::{AdditionalHeader, Header1, Header2};
pub use restrictive_airspace::RestrictiveAirspace;
pub use runway::Runway;
pub use waypoint::Waypoint;

pub use crate::record::RawRecord;

use log::{debug, trace, warn};

use crate::record::RECORD_LENGTH;
use crate::Version;

#[derive(Debug)]
pub enum RecordKind {
    Airport,
    ControlledAirspace,
    /// 6.2 Header Record, with its number in the columns 4 and 5.
    Header,
    RestrictiveAirspace,
    Waypoint,
    Runway,
}

pub struct Records<'a> {
    data: &'a [u8],
    pos: usize,
    version: Version,
}

impl<'a> Records<'a> {
    /// Creates a new record iterator from a byte slice that is written in
    /// the `version`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use crate::arinc424::records::{Airport, RecordKind, Records};
    /// # use crate::arinc424::{Error, Version};
    /// #
    /// # fn parse_records(data: &[u8]) -> Result<(), Error> {
    /// for (kind, raw) in Records::new(data, Version::V18) {
    ///     match kind {
    ///         RecordKind::Airport => {
    ///             let arpt = Airport::try_from(raw)?;
    ///             // now you can read the airport's fields or convert it
    ///             // to some other type
    ///         },
    ///         _ => {},
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(data: &'a [u8], version: Version) -> Self {
        debug!("parsing ARINC 424 data ({} bytes)", data.len());
        Self {
            data,
            pos: 0,
            version,
        }
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = (RecordKind, RawRecord<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        while self.pos + RECORD_LENGTH <= self.data.len() {
            // Standard or tailored record type
            match self.data[self.pos] {
                b'S' | b'T' => {
                    let record = &self.data[self.pos..self.pos + RECORD_LENGTH];
                    self.pos += RECORD_LENGTH;

                    // just a convenience...
                    macro_rules! record {
                        ($t:expr) => {
                            return Some(($t, RawRecord::new(record, self.version)))
                        };
                    }

                    let sec_code = record[4];
                    let sub_code = record[5];

                    match (sec_code, sub_code) {
                        (b'E', b'A') | (b'P', b'C') => {
                            trace!(
                                "parsed waypoint record at byte offset {}",
                                self.pos - RECORD_LENGTH
                            );
                            record!(RecordKind::Waypoint);
                        }
                        (b'P', b' ') => match record[12] {
                            b'A' => {
                                trace!(
                                    "parsed airport record at byte offset {}",
                                    self.pos - RECORD_LENGTH
                                );
                                record!(RecordKind::Airport);
                            }
                            b'G' => {
                                if record[21] == b'0' {
                                    trace!(
                                        "parsed runway record at byte offset {}",
                                        self.pos - RECORD_LENGTH
                                    );
                                    // primary record
                                    record!(RecordKind::Runway)
                                }
                            }
                            _ => {}
                        },
                        (b'U', b'C') => {
                            trace!(
                                "parsed controlled airspace record at byte offset {}",
                                self.pos - RECORD_LENGTH
                            );
                            record!(RecordKind::ControlledAirspace);
                        }
                        (b'U', b'R') => {
                            trace!(
                                "parsed restricted airspace record at byte offset {}",
                                self.pos - RECORD_LENGTH
                            );
                            record!(RecordKind::RestrictiveAirspace)
                        }
                        _ => {
                            trace!(
                                "skipping unhandled record (sec={}, sub={}) at byte offset {}",
                                sec_code as char,
                                sub_code as char,
                                self.pos - RECORD_LENGTH
                            );
                        }
                    }
                }
                b'H' if self.data[self.pos..].starts_with(b"HDR") => {
                    let record = &self.data[self.pos..self.pos + RECORD_LENGTH];
                    trace!("parsed header record at byte offset {}", self.pos);
                    self.pos += RECORD_LENGTH;
                    return Some((RecordKind::Header, RawRecord::new(record, self.version)));
                }
                b'\n' | b'\r' => {
                    self.pos += 1;
                }
                byte => {
                    warn!(
                        "skipping unexpected byte 0x{:02X} at offset {}",
                        byte, self.pos
                    );
                    self.pos += 1;
                }
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the T in the header's REPORT does not start a tailored record
    const DATA: &'static [u8] = b"HDR05                                 REPORT DATA ERRORS TO FAA                 TEL 800 638 8972                                    \n\
SUSAP KJFKK6AJFK     0     145YHN40382374W073464329W013000013         1800018000C    MNAR    JOHN F KENNEDY INTL           300671912\n";

    #[test]
    fn reads_record_after_header() {
        let mut records = Records::new(DATA, Version::V18);

        let (kind, raw) = records.next().expect("header should be found");
        assert!(matches!(kind, RecordKind::Header));
        assert!(raw.bytes().starts_with(b"HDR05"));

        let (kind, raw) = records.next().expect("airport should be found");
        assert!(matches!(kind, RecordKind::Airport));
        assert!(raw.bytes().starts_with(b"SUSAP KJFK"));

        assert!(records.next().is_none());
    }

    #[test]
    fn records_carry_version_of_data() {
        for version in [Version::V17, Version::V18, Version::V23] {
            for (_, raw) in Records::new(DATA, version) {
                assert_eq!(raw, RawRecord::new(raw.bytes(), version));
            }
        }
    }
}
