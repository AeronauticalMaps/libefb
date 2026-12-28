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

use std::ops::RangeBounds;

use crate::{Error, ErrorKind, FixedField};

/// The fixed length of an ARINC 424 record in bytes.
pub const RECORD_LENGTH: usize = 132;

/// The ARINC 424 version a record is written in.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Version {
    /// ARINC 424-17
    V17,
    /// ARINC 424-18
    V18,
    /// ARINC 424-23
    V23,
}

/// The bytes of a record together with the version they are written in.
///
/// # Examples
///
/// ```
/// use arinc424::records::{Airport, RawRecord};
///
/// # fn main() -> Result<(), arinc424::Error> {
/// let data = b"SEURP EDDHEDA        0        N N53374900E009591762E002000053                   P    MWGE    HAMBURG                       356462409";
/// let arpt = Airport::try_from(RawRecord::v23(data))?;
/// assert_eq!(arpt.arpt_ident.as_str(), "EDDH");
/// #     Ok(())
/// # }
/// ```
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct RawRecord<'a> {
    bytes: &'a [u8],
    version: Version,
}

impl<'a> RawRecord<'a> {
    /// Creates a raw record from bytes that are written in the `version`.
    pub fn new(bytes: &'a [u8], version: Version) -> Self {
        Self { bytes, version }
    }

    /// Creates a raw record from ARINC 424-17 bytes.
    pub fn v17(bytes: &'a [u8]) -> Self {
        Self::new(bytes, Version::V17)
    }

    /// Creates a raw record from ARINC 424-18 bytes.
    pub fn v18(bytes: &'a [u8]) -> Self {
        Self::new(bytes, Version::V18)
    }

    /// Creates a raw record from ARINC 424-23 bytes.
    pub fn v23(bytes: &'a [u8]) -> Self {
        Self::new(bytes, Version::V23)
    }

    /// Returns the bytes of the record.
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
}

/// An ARINC 424 record type.
pub trait Record<'a>: Sized {
    /// Parse this record type from a field iterator.
    ///
    /// # Errors
    ///
    /// Returns an error if the buffer is too short or contains invalid data.
    fn parse(fields: Fields<'a>) -> Result<Self, Error>;

    /// Parse this record type from a raw record.
    ///
    /// # Errors
    ///
    /// Returns an error if there are not 132 bytes or any error returned by
    /// [`parse`][Record::parse].
    fn from_raw(raw: RawRecord<'a>) -> Result<Self, Error> {
        if raw.bytes.len() == RECORD_LENGTH {
            Self::parse(Fields::new(raw))
        } else {
            Err(ErrorKind::InvalidRecordLength {
                actual: raw.bytes.len(),
            }
            .at(0..raw.bytes.len()))
        }
    }
}

pub struct Fields<'a> {
    bytes: &'a [u8],
    index: usize,
    version: Version,
}

impl<'a> Fields<'a> {
    pub fn new(raw: RawRecord<'a>) -> Self {
        Self {
            bytes: raw.bytes,
            index: 0,
            version: raw.version,
        }
    }

    /// Reads the next field, and advances the position by the field's length.
    ///
    /// # Errors
    ///
    /// Returns an error if parsing the field fails.
    #[inline]
    pub fn next<F>(&mut self) -> Result<F, Error>
    where
        F: FixedField<'a>,
    {
        let field = F::from_bytes(&self.bytes[self.index..], self.index, self.version)?;
        self.index += F::LENGTH;
        Ok(field)
    }

    /// Reads the next field if the record's version is one of the `versions`
    /// that define it.
    ///
    /// Returns `None` for any other version and skips the field's columns
    /// without checking them.
    ///
    /// # Errors
    ///
    /// Returns an error if parsing the field fails.
    #[inline]
    pub fn next_in<F>(&mut self, versions: impl RangeBounds<Version>) -> Result<Option<F>, Error>
    where
        F: FixedField<'a>,
    {
        if versions.contains(&self.version) {
            self.next()
        } else {
            self.skip(F::LENGTH);
            Ok(None)
        }
    }

    /// Skips `n` bytes, advancing the position without parsing.
    #[inline]
    pub fn skip(&mut self, n: usize) -> &mut Self {
        self.index += n;
        self
    }

    /// Jumps to the position, which is the column counted from 1.
    #[inline]
    pub fn seek(&mut self, position: usize) -> &mut Self {
        self.index = position - 1;
        self
    }
}
