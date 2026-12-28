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

use crate::fields::*;
use crate::{Alphanumeric, Numeric, Record};

/// 6.2.1 Header Record 1
#[derive(Record)]
pub struct Header1<'a> {
    #[arinc424(skip(3))]
    pub header_number: Numeric<'a, 2>,
    pub file_name: Alphanumeric<'a, 15>,
    pub version_number: Numeric<'a, 3>,
    pub production_test_flag: ProductionTestFlag,
    /// Number of characters in each data record.
    pub record_length: Numeric<'a, 4>,
    /// Number of data records in the file.
    pub record_count: Numeric<'a, 7>,
    pub cycle_date: Cycle<'a>,
    /// Date the file was created, as `DD-MMM-YYYY`.
    #[arinc424(skip(2))]
    pub creation_date: Alphanumeric<'a, 11>,
    /// UTC time the file was created, as `HH:MM:SS`.
    pub creation_time: Alphanumeric<'a, 8>,
    #[arinc424(skip(1))]
    pub data_supplier_ident: Alphanumeric<'a, 16>,
    pub target_customer_ident: Option<Alphanumeric<'a, 16>>,
    pub database_part_number: Option<Alphanumeric<'a, 20>>,
    /// CRC-32 of the file as hexadecimal digits.
    #[arinc424(field = 125)]
    pub file_crc: Alphanumeric<'a, 8>,
}

/// 6.2.2 Header Record 2
#[derive(Record)]
pub struct Header2<'a> {
    #[arinc424(skip(3))]
    pub header_number: Numeric<'a, 2>,
    /// Effective date as `DD-MMM-YYYY`, or `None` if the cycle date applies.
    pub effective_date: Option<Alphanumeric<'a, 11>>,
    /// Expiration date as `DD-MMM-YYYY`, or `None` if the cycle date applies.
    pub expiration_date: Option<Alphanumeric<'a, 11>>,
    #[arinc424(skip(1))]
    pub supplier_text_field: Option<Alphanumeric<'a, 30>>,
    pub descriptive_text: Option<Alphanumeric<'a, 30>>,
}

/// 6.2.3 Additional Header Record
///
/// Any header record after Header Record 2. The specification allows these
/// records but defines no fields for them, so everything after the header
/// number is free text of the data supplier.
#[derive(Record)]
pub struct AdditionalHeader<'a> {
    #[arinc424(skip(3))]
    pub header_number: Numeric<'a, 2>,
    /// Free text in the columns 6 to 132.
    pub text: Option<Alphanumeric<'a, 127>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RawRecord;

    const HEADER_1: &'static [u8] = b"HDR01FAACIFP18      001P013203971602513  04-DEC-202519:32:42  U.S.A. DOT FAA                                                F05D470A";
    const HEADER_2: &'static [u8] = b"HDR02                                 FEDERAL AVIATION ADMINISTRATION                                                               ";
    const HEADER_5: &'static [u8] = b"HDR05                                 REPORT DATA ERRORS TO FAA                 TEL 800 638 8972                                    ";

    #[test]
    fn header_record_1() {
        let hdr = Header1::try_from(RawRecord::v18(HEADER_1)).expect("header should parse");

        assert_eq!(hdr.header_number.as_u8(), Ok(1));
        assert_eq!(hdr.file_name.as_str(), "FAACIFP18");
        assert_eq!(hdr.version_number.as_u8(), Ok(1));
        assert_eq!(hdr.production_test_flag, ProductionTestFlag::Production);
        assert_eq!(hdr.record_length.as_u16(), Ok(132));
        assert_eq!(hdr.record_count.as_u32(), Ok(397160));
        assert_eq!(hdr.cycle_date.year(), Ok(25));
        assert_eq!(hdr.cycle_date.cycle(), Ok(13));
        assert_eq!(hdr.creation_date.as_str(), "04-DEC-2025");
        assert_eq!(hdr.creation_time.as_str(), "19:32:42");
        assert_eq!(hdr.data_supplier_ident.as_str(), " U.S.A. DOT FAA");
        assert_eq!(hdr.target_customer_ident, None);
        assert_eq!(hdr.database_part_number, None);
        assert_eq!(hdr.file_crc.as_str(), "F05D470A");
    }

    #[test]
    fn header_record_2() {
        let hdr = Header2::try_from(RawRecord::v18(HEADER_2)).expect("header should parse");

        assert_eq!(hdr.header_number.as_u8(), Ok(2));
        assert_eq!(hdr.effective_date, None);
        assert_eq!(hdr.expiration_date, None);
        // the FAA's text runs across both text fields
        assert_eq!(
            hdr.supplier_text_field.map(|text| text.as_str()),
            Some("          FEDERAL AVIATION ADM")
        );
        assert_eq!(
            hdr.descriptive_text.map(|text| text.as_str()),
            Some("INISTRATION")
        );
    }

    #[test]
    fn additional_header_record() {
        let hdr =
            AdditionalHeader::try_from(RawRecord::v18(HEADER_5)).expect("header should parse");

        assert_eq!(hdr.header_number.as_u8(), Ok(5));
        assert_eq!(
            hdr.text.map(|text| text.as_str().trim_start()),
            Some("REPORT DATA ERRORS TO FAA                 TEL 800 638 8972")
        );
    }
}
