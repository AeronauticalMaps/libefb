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

use std::borrow::Cow;
use std::error;
use std::fmt;
use std::ops::Range;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// An error that occurred while parsing a record or one of its fields.
///
/// The error points to the [`columns`](Error::columns) of the record at
/// which the parsing failed: the invalid character, the first byte that is
/// not a digit, or the invalid value. The columns are byte offsets into the
/// record and count from 0.
///
/// # Examples
///
/// ```
/// use arinc424::records::{Airport, RawRecord};
///
/// // the latitude of EDDH starts with an X instead of N or S
/// let data = b"SEURP EDDHEDA        0        N X53374900E009591762E002000053                   P    MWGE    HAMBURG                       356462409";
/// let arpt = Airport::try_from(RawRecord::v23(data)).expect("airport should parse");
/// let error = arpt.latitude.as_decimal().expect_err("latitude should be invalid");
/// assert_eq!(error.columns, 32..33);
/// assert_eq!(&data[error.columns], b"X");
/// ```
#[derive(Clone, Eq, PartialEq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Error {
    /// The columns of the record at which the error occurred.
    pub columns: Range<usize>,
    /// What went wrong.
    pub kind: ErrorKind,
}

/// The kind of an [`Error`].
///
/// The field names and expectations are borrowed from the parser and only
/// owned when an error is deserialized.
#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum ErrorKind {
    InvalidRecordLength {
        actual: usize,
    },
    InvalidFieldLength {
        expected: usize,
        actual: usize,
    },
    InvalidCharacter {
        field: Cow<'static, str>,
        byte: u8,
        expected: Cow<'static, str>,
    },
    InvalidVariant {
        field: Cow<'static, str>,
        bytes: Vec<u8>,
        expected: Cow<'static, str>,
    },
    NotANumber {
        bytes: Vec<u8>,
    },
}

impl ErrorKind {
    /// Returns this kind as error at the `columns` of the record.
    ///
    /// # Examples
    ///
    /// ```
    /// use arinc424::ErrorKind;
    ///
    /// let error = ErrorKind::NotANumber { bytes: b"1X3".to_vec() }.at(41..42);
    /// assert_eq!(error.columns, 41..42);
    /// ```
    pub fn at(self, columns: Range<usize>) -> Error {
        Error {
            columns,
            kind: self,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // the message counts the columns from 1, as ARINC 424 does
        let Range { start, end } = self.columns;
        match end - start {
            0 => write!(f, "{}", self.kind),
            1 => write!(f, "column {}: {}", start + 1, self.kind),
            _ => write!(f, "columns {}-{end}: {}", start + 1, self.kind),
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRecordLength { actual } => {
                write!(f, "record should be 132 byte long but is {actual}")
            }
            Self::InvalidFieldLength { expected, actual } => {
                write!(f, "field should be {expected} byte long but is {actual}")
            }
            Self::InvalidCharacter {
                field,
                byte,
                expected,
            } => {
                write!(
                    f,
                    "{field} is \"{}\" but should be {expected}",
                    *byte as char
                )
            }
            Self::InvalidVariant {
                field,
                bytes,
                expected,
            } => {
                let s = String::from_utf8_lossy(bytes);
                write!(f, "found \"{s}\" in {field} but should be {expected}")
            }
            Self::NotANumber { bytes } => {
                let s = String::from_utf8_lossy(bytes);
                write!(f, "field should be a number but is \"{s}\"")
            }
        }
    }
}

impl error::Error for Error {}
