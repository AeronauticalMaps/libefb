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

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum Source {
    GovernmentSources,
    OtherSources,
    BearingInTrue,
}

impl FixedField<'_> for Source {
    const LENGTH: usize = 1;

    fn from_bytes(bytes: &[u8], start: usize, version: Version) -> Result<Self, Error> {
        match bytes[0] {
            b'Y' => Ok(Self::GovernmentSources),
            b'N' | b' ' => Ok(Self::OtherSources),
            b'T' if version >= Version::V23 => Ok(Self::BearingInTrue),
            byte => Err(ErrorKind::InvalidCharacter {
                field: "Source".into(),
                byte,
                expected: "Y, N or, since ARINC 424-23, T".into(),
            }
            .at(start..start + Self::LENGTH)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bearing_in_true_since_v23() {
        assert_eq!(
            Source::from_bytes(b"T", 0, Version::V23),
            Ok(Source::BearingInTrue)
        );
        assert!(Source::from_bytes(b"T", 0, Version::V17).is_err());
        assert!(Source::from_bytes(b"T", 0, Version::V18).is_err());
    }
}
