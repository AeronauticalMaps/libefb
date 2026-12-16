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

//! The OFMX code lists that the features read.
//!
//! Each list names the values of `OFMX-DataTypes.xsd` whose meaning is
//! known. Any other value, such as the airspace type `DRA` that the schema
//! doesn't explain, is kept as `Other`.

use std::fmt;

use crate::Error;

/// A value of an OFMX code list.
pub(crate) trait Code {
    fn from_code(code: &str) -> Self;
}

/// Reads a code from its text, for [`crate::stream::Stream::read_text`].
pub(crate) fn code<T: Code>(text: &str) -> Result<T, Error> {
    Ok(T::from_code(text))
}

macro_rules! code_list {
    (
        $(#[$meta:meta])*
        $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident = $code:literal,)*
        }
    ) => {
        $(#[$meta])*
        #[allow(non_camel_case_types)]
        #[derive(Clone, Eq, PartialEq, Hash, Debug)]
        pub enum $name {
            $($(#[$variant_meta])* $variant,)*
            /// A value outside the list.
            Other(String),
        }

        impl $name {
            /// Returns the code as OFMX writes it.
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $code,)*
                    Self::Other(code) => code,
                }
            }
        }

        impl Code for $name {
            fn from_code(code: &str) -> Self {
                match code {
                    $($code => Self::$variant,)*
                    other => Self::Other(other.to_string()),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

/////////////////////////////////////////////////////////////////////////////
// Code Lists
/////////////////////////////////////////////////////////////////////////////

code_list! {
    /// The type of a designated point (codeTypeDesigPt).
    CodeTypeDesigPt {
        /// A five-letter name-code designator assigned by ICAO.
        ICAO = "ICAO",
        /// A point at an aerodrome or heliport.
        ADHP = "ADHP",
        /// A point named by its coordinates.
        COORD = "COORD",
        /// A VFR reporting point.
        VFR_RP = "VFR-RP",
        /// A mandatory VFR reporting point.
        VFR_MRP = "VFR-MRP",
        /// A VFR en-route point.
        VFR_ENR = "VFR-ENR",
        /// A VFR point for gliders.
        VFR_GLDR = "VFR-GLDR",
        /// A VFR point for helicopters.
        VFR_HELI = "VFR-HELI",
        /// A town.
        TOWN = "TOWN",
        /// A mountain top.
        MOUNTAIN_TOP = "MOUNTAIN-TOP",
        /// A mountain pass.
        MOUNTAIN_PASS = "MOUNTAIN-PASS",
        /// Any other point.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The type of an aerodrome or heliport (codeTypeAdHp).
    CodeTypeAdHp {
        /// An aerodrome only.
        AD = "AD",
        /// An aerodrome with a helicopter landing area.
        AH = "AH",
        /// A heliport only.
        HP = "HP",
        /// A landing site.
        LS = "LS",
    }
}

code_list! {
    /// The unit of an elevation (uomElev).
    UomElev {
        /// Feet.
        FT = "FT",
        /// Metres.
        M = "M",
    }
}

code_list! {
    /// The geodetic datum a position is given in (codeDatum).
    CodeDatum {
        /// World Geodetic System 1984.
        WGE = "WGE",
        /// World Geodetic System 1972.
        WGC = "WGC",
        /// European 1950.
        EUS = "EUS",
        /// European 1979.
        EUT = "EUT",
        /// Austria NS.
        ANS = "ANS",
        /// Belgium 1950.
        BEL = "BEL",
        /// Berne 1873.
        BRN = "BRN",
        /// CH-1903.
        CHI = "CHI",
        /// Danish Geodetic Institute 1934.
        DGI = "DGI",
        /// Nouvelle Triangulation de France with the Greenwich meridian.
        IGF = "IGF",
        /// Potsdam.
        POT = "POT",
        /// Greek Geodetic Reference System 1987.
        GRK = "GRK",
        /// Hjorsey 1955.
        HJO = "HJO",
        /// Ireland 1965.
        IRL = "IRL",
        /// Rome 1940.
        ROM = "ROM",
        /// Nouvelle Triangulation de Luxembourg.
        IGL = "IGL",
        /// Ordnance Survey of Great Britain 1936.
        OGB = "OGB",
        /// Portugal DLX.
        DLX = "DLX",
        /// Portugal 1973.
        PRD = "PRD",
        /// RNB 72 of Belgium.
        RNB = "RNB",
        /// RT90 of Sweden.
        STO = "STO",
        /// North American 1927.
        NAS = "NAS",
        /// North American 1983.
        NAW = "NAW",
        /// Another or an unknown datum.
        U = "U",
    }
}
