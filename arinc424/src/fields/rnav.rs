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

/// 5.82 Waypoint Usage, whether the waypoint is used for RNAV
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub struct RNAV(bool);

impl FixedField<'_> for RNAV {
    const LENGTH: usize = 1;

    fn from_bytes(bytes: &'_ [u8], start: usize, _version: Version) -> Result<Self, Error> {
        match bytes[0] {
            b'R' => Ok(Self(true)),
            b' ' => Ok(Self(false)),
            byte => Err(ErrorKind::InvalidCharacter {
                field: "RNAV".into(),
                byte,
                expected: "R or blank".into(),
            }
            .at(start..start + Self::LENGTH)),
        }
    }
}

impl From<RNAV> for bool {
    fn from(value: RNAV) -> Self {
        value.0
    }
}
