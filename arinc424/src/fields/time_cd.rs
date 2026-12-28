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

use crate::{Error, ErrorKind, FixedField, Version};

/// 5.131 Time Code
///
/// ARINC 424-17 has no code for active times that are announced by NOTAM and
/// leaves the field of a primary record blank.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum TimeCode {
    ActiveContinuouslyIncludingHolidays,
    ActiveContinuouslyExcludingHoliday,
    ActiveNonContinuously,
    ActiveTimesAnnouncedByNOTAM,
    ActiveTimesNotSpecified,
}

impl FixedField<'_> for TimeCode {
    const LENGTH: usize = 1;

    fn from_bytes(bytes: &'_ [u8], start: usize, version: Version) -> Result<Self, Error> {
        match bytes[0] {
            b'C' => Ok(Self::ActiveContinuouslyIncludingHolidays),
            b'H' => Ok(Self::ActiveContinuouslyExcludingHoliday),
            b'N' => Ok(Self::ActiveNonContinuously),
            b'P' if version > Version::V17 => Ok(Self::ActiveTimesAnnouncedByNOTAM),
            b'U' if version > Version::V17 => Ok(Self::ActiveTimesNotSpecified),
            byte => Err(ErrorKind::InvalidCharacter {
                field: "Time Code".into(),
                byte,
                expected: "C, H, N or, after ARINC 424-17, P or U".into(),
            }
            .at(start..start + Self::LENGTH)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_notam_and_unspecified_after_v17() {
        assert_eq!(
            TimeCode::from_bytes(b"P", 0, Version::V23),
            Ok(TimeCode::ActiveTimesAnnouncedByNOTAM)
        );
        assert_eq!(
            TimeCode::from_bytes(b"U", 0, Version::V23),
            Ok(TimeCode::ActiveTimesNotSpecified)
        );

        assert!(TimeCode::from_bytes(b"P", 0, Version::V17).is_err());
        assert!(TimeCode::from_bytes(b"U", 0, Version::V17).is_err());
    }
}
