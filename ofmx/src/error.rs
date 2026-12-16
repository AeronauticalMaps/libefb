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

use std::error;
use std::fmt;

/// Errors that occur while reading an OFMX document.
#[derive(Clone, Eq, PartialEq, Hash, Debug)]
pub enum Error {
    /// The document is not well-formed XML.
    InvalidXml(String),
    /// The root element is not an `OFMX-Snapshot` or lacks one of the
    /// attributes the snapshot is read with.
    InvalidSnapshot(String),
    /// The snapshot's `version` is not a supported OFMX version.
    UnknownVersion(String),
    /// A record of the document has an invalid value. Only this record is
    /// affected; the rest of the document can still be read.
    InvalidRecord(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidXml(e) => write!(f, "invalid XML: {e}"),
            Self::InvalidSnapshot(e) => write!(f, "invalid OFMX snapshot: {e}"),
            Self::UnknownVersion(version) => write!(f, "unsupported OFMX version {version}"),
            Self::InvalidRecord(e) => write!(f, "invalid OFMX record: {e}"),
        }
    }
}

impl error::Error for Error {}

impl From<quick_xml::Error> for Error {
    fn from(err: quick_xml::Error) -> Self {
        Self::InvalidXml(err.to_string())
    }
}
