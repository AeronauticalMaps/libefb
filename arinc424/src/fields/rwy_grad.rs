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

use crate::{Error, ErrorKind, FixedField, Version};

/// 5.212 Runway Gradient (RWY GRAD)
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub struct RwyGrad(f32);

impl RwyGrad {
    /// Returns the gradient in percent, which is negative if the runway slopes
    /// downward from the start of the take-off roll.
    pub fn as_decimal(&self) -> f32 {
        self.0
    }
}

impl FixedField<'_> for RwyGrad {
    const LENGTH: usize = 6;

    fn from_bytes(bytes: &'_ [u8], start: usize, version: Version) -> Result<Self, Error> {
        // the field is only 5 characters long before ARINC 424-23
        let thousandths = if version < Version::V23 {
            parse_numeric!(4, u32, bytes[1..5], start + 1)?
        } else {
            parse_numeric!(5, u32, bytes[1..6], start + 1)?
        };
        let grad = thousandths as f32 / 1000.0;

        match bytes[0] {
            b'+' => Ok(Self(grad)),
            b'-' => Ok(Self(-grad)),
            byte => Err(ErrorKind::InvalidCharacter {
                field: "Runway Gradient".into(),
                byte,
                expected: "+ or -".into(),
            }
            .at(start..start + 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_upward_gradient() {
        assert_eq!(
            RwyGrad::from_bytes(b"+10000", 0, Version::V23),
            Ok(RwyGrad(10.0))
        );
    }

    #[test]
    fn parses_downward_gradient() {
        assert_eq!(
            RwyGrad::from_bytes(b"-00450", 0, Version::V23),
            Ok(RwyGrad(-0.45))
        );
    }

    #[test]
    fn parses_five_character_gradient_before_v23() {
        for version in [Version::V17, Version::V18] {
            assert_eq!(
                RwyGrad::from_bytes(b"+0450 ", 0, version),
                Ok(RwyGrad(0.45))
            );
            assert_eq!(
                RwyGrad::from_bytes(b"-0300 ", 0, version),
                Ok(RwyGrad(-0.3))
            );
        }
    }
}
