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
    /// The type of a VOR (codeTypeVor).
    CodeTypeVor {
        /// A conventional VOR.
        VOR = "VOR",
        /// A Doppler VOR.
        DVOR = "DVOR",
        /// Any other VOR.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The class of an NDB (codeClassNdb).
    CodeClassNdb {
        /// An en-route NDB.
        B = "B",
        /// A locator.
        L = "L",
        /// A marine beacon.
        M = "M",
        /// Any other NDB.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The unit of a frequency (uomFreq).
    UomFreq {
        /// Hertz.
        HZ = "HZ",
        /// Kilohertz.
        KHZ = "KHZ",
        /// Megahertz.
        MHZ = "MHZ",
        /// Gigahertz.
        GHZ = "GHZ",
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
    /// The composition of a surface (codeCompositionSfc).
    CodeCompositionSfc {
        /// Asphalt.
        ASPH = "ASPH",
        /// Asphalt and grass.
        ASP_GRS = "ASP+GRS",
        /// Concrete.
        CONC = "CONC",
        /// Concrete and asphalt.
        CONC_ASPH = "CONC+ASPH",
        /// Concrete and grass.
        CONC_GRS = "CONC+GRS",
        /// Grass.
        GRASS = "GRASS",
        /// Sand.
        SAND = "SAND",
        /// Water.
        WATER = "WATER",
        /// Bituminous surfaces bound in place.
        BITUM = "BITUM",
        /// Brick.
        BRICK = "BRICK",
        /// Water-bound crushed rock.
        MACADAM = "MACADAM",
        /// Stone.
        STONE = "STONE",
        /// Coral.
        CORAL = "CORAL",
        /// Clay.
        CLAY = "CLAY",
        /// A high iron clay of tropical areas.
        LATERITE = "LATERITE",
        /// Graded or rolled earth.
        GRADE = "GRADE",
        /// Gravel.
        GRAVE = "GRAVE",
        /// Ice.
        ICE = "ICE",
        /// Snow.
        SNOW = "SNOW",
        /// A protective laminate, usually of rubber.
        MEMBRANE = "MEMBRANE",
        /// Steel or aluminium.
        METAL = "METAL",
        /// A portable landing mat.
        MATS = "MATS",
        /// Pierced steel planking.
        PSP = "PSP",
        /// Wood.
        WOOD = "WOOD",
        /// Any other surface.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The type of a declared distance of a runway direction
    /// (codeTypeDeclDistRwy).
    CodeTypeDeclDistRwy {
        /// The landing distance available.
        LDA = "LDA",
        /// The take-off run available.
        TORA = "TORA",
        /// The take-off distance available.
        TODA = "TODA",
        /// The accelerate-stop distance available.
        ASDA = "ASDA",
        /// The displacement of the threshold.
        DPLM = "DPLM",
        /// Any other distance.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The period of the day something applies to (codeDayPeriod).
    CodeDayPeriod {
        /// By day.
        D = "D",
        /// By night.
        N = "N",
        /// By day and night.
        A = "A",
        /// Any other period.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The unit of a horizontal distance (uomDistHorz).
    UomDistHorz {
        /// Nautical miles.
        NM = "NM",
        /// Kilometres.
        KM = "KM",
        /// Metres.
        M = "M",
        /// Feet.
        FT = "FT",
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
    /// The type of an airspace (codeTypeAs).
    CodeTypeAs {
        /// A national airspace system.
        NAS = "NAS",
        /// A flight information region.
        FIR = "FIR",
        /// A part of a flight information region.
        FIR_P = "FIR-P",
        /// An upper flight information region.
        UIR = "UIR",
        /// A part of an upper flight information region.
        UIR_P = "UIR-P",
        /// A control area.
        CTA = "CTA",
        /// A part of a control area.
        CTA_P = "CTA-P",
        /// An oceanic control area.
        OCA = "OCA",
        /// A part of an oceanic control area.
        OCA_P = "OCA-P",
        /// An upper control area.
        UTA = "UTA",
        /// A part of an upper control area.
        UTA_P = "UTA-P",
        /// A terminal control area.
        TMA = "TMA",
        /// A part of a terminal control area.
        TMA_P = "TMA-P",
        /// A control zone.
        CTR = "CTR",
        /// A part of a control zone.
        CTR_P = "CTR-P",
        /// An oceanic transition area.
        OTA = "OTA",
        /// A control sector.
        SECTOR = "SECTOR",
        /// A temporarily consolidated sector.
        SECTOR_C = "SECTOR-C",
        /// A temporary segregated area.
        TSA = "TSA",
        /// A temporary reserved area.
        TRA = "TRA",
        /// A cross border area.
        CBA = "CBA",
        /// An airspace with a reduced co-ordination procedure.
        RCA = "RCA",
        /// A regulated airspace that no other type covers.
        RAS = "RAS",
        /// An airway in the form of a corridor.
        AWY = "AWY",
        /// A prohibited area.
        P = "P",
        /// A restricted area.
        R = "R",
        /// A restricted area manageable by an airspace management cell.
        R_AMC = "R-AMC",
        /// A danger area.
        D = "D",
        /// A danger area manageable by an airspace management cell.
        D_AMC = "D-AMC",
        /// Dangerous activities outside of a danger area.
        D_OTHER = "D-OTHER",
        /// An air defence identification zone.
        ADIZ = "ADIZ",
        /// An airspace for which no flight information region is defined.
        NO_FIR = "NO-FIR",
        /// A part of an airspace that is used in aggregations.
        PART = "PART",
        /// An airspace with a specified class.
        CLASS = "CLASS",
        /// A political or administrative area.
        POLITICAL = "POLITICAL",
        /// An alert area.
        A = "A",
        /// A warning area.
        W = "W",
        /// An airspace protected from specific air traffic.
        PROTECT = "PROTECT",
        /// A minimum altitude area.
        AMA = "AMA",
        /// An altimeter setting region.
        ASR = "ASR",
        /// A radio mandatory zone.
        RMZ = "RMZ",
        /// A transponder mandatory zone.
        TMZ = "TMZ",
        /// An area for gliders, only in OFMX 0.1.
        GLDR = "GLDR",
        /// An area for hang gliders and paragliders, only in OFMX 0.1.
        HPGLDR = "HPGLDR",
    }
}

code_list! {
    /// The class of an airspace (codeClassAs) according to ICAO Annex 11.
    CodeClassAs {
        /// Class A.
        A = "A",
        /// Class B.
        B = "B",
        /// Class C.
        C = "C",
        /// Class D.
        D = "D",
        /// Class E.
        E = "E",
        /// Class F.
        F = "F",
        /// Class G.
        G = "G",
        /// Any other class.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The reference of a vertical distance (codeDistVer).
    CodeDistVer {
        /// The height above the ground.
        HEI = "HEI",
        /// The altitude above mean sea level.
        ALT = "ALT",
        /// The height above the WGS 84 ellipsoid.
        W84 = "W84",
        /// The altimeter setting that reads zero on the ground.
        QFE = "QFE",
        /// The altimeter setting that reads the elevation on the ground.
        QNH = "QNH",
        /// The standard altimeter setting.
        STD = "STD",
        /// Any other reference.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The unit of a vertical distance (uomDistVer).
    UomDistVer {
        /// Feet.
        FT = "FT",
        /// Metres.
        M = "M",
        /// Flight level in hundreds of feet.
        FL = "FL",
        /// Standard metres in tens of metres.
        SM = "SM",
    }
}

code_list! {
    /// The activity in an airspace or the reason for it (codeActivity).
    CodeActivity {
        /// Aerodrome traffic.
        TFC_AD = "TFC-AD",
        /// Helicopter traffic.
        TFC_HELI = "TFC-HELI",
        /// Training.
        TRG = "TRG",
        /// Aerobatics.
        ACROBAT = "ACROBAT",
        /// An air show.
        AIRSHOW = "AIRSHOW",
        /// Aerial sports.
        SPORT = "SPORT",
        /// Ultralight flights.
        ULM = "ULM",
        /// Gliding.
        GLIDER = "GLIDER",
        /// Paragliding.
        PARAGLIDER = "PARAGLIDER",
        /// Hang gliding.
        HANGGLIDER = "HANGGLIDER",
        /// Parachute jumping.
        PARACHUTE = "PARACHUTE",
        /// Droppings.
        DROP = "DROP",
        /// Hot air balloons.
        BALLOON = "BALLOON",
        /// The ascent of radiosondes or meteorological balloons.
        ASCENT = "ASCENT",
        /// Space flight operations.
        SPACEFLT = "SPACEFLT",
        /// Unmanned aerial vehicles.
        UAV = "UAV",
        /// Aerial work.
        WORK = "WORK",
        /// Seasonal crop dusting.
        DUSTING = "DUSTING",
        /// Fire fighting.
        FIRE = "FIRE",
        /// Military operations.
        MILOPS = "MILOPS",
        /// Refuelling.
        REFUEL = "REFUEL",
        /// The climb-out of jet aircraft.
        JETCLIMB = "JETCLIMB",
        /// Air combat and exercises.
        EXERCISE = "EXERCISE",
        /// Target towing.
        TOWING = "TOWING",
        /// Ship exercises.
        NAVAL = "NAVAL",
        /// The flight of guided missiles.
        MISSILES = "MISSILES",
        /// Aerial gunnery.
        AIRGUN = "AIRGUN",
        /// Artillery firing, with the spelling of the schema.
        ARTILERY = "ARTILERY",
        /// Shooting from the ground.
        SHOOT = "SHOOT",
        /// Blasting operations.
        BLAST = "BLAST",
        /// Underwater explosions.
        WATERBLAST = "WATERBLAST",
        /// The firing of anti-hail rockets.
        ANTIHAIL = "ANTIHAIL",
        /// Bird hazard.
        BIRD = "BIRD",
        /// Bird migration.
        BIRD_MGR = "BIRD-MGR",
        /// Fireworks.
        FIREWORK = "FIREWORK",
        /// High intensity radio transmissions.
        HI_RADIO = "HI-RADIO",
        /// High intensity lights.
        HI_LIGHT = "HI-LIGHT",
        /// Laser light.
        LASER = "LASER",
        /// A nature reserve.
        NATURE = "NATURE",
        /// Sensitive fauna.
        FAUNA = "FAUNA",
        /// Noise abatement.
        NO_NOISE = "NO-NOISE",
        /// An accident investigation.
        ACCIDENT = "ACCIDENT",
        /// A highly populated area.
        POPULATION = "POPULATION",
        /// Public figures.
        VIP = "VIP",
        /// The president.
        VIP_PRES = "VIP-PRES",
        /// The vice president.
        VIP_VICE = "VIP-VICE",
        /// An oil field.
        OIL = "OIL",
        /// A gas field.
        GAZ = "GAZ",
        /// An oil refinery.
        IND_OIL = "IND-OIL",
        /// A chemical plant.
        IND_CHEM = "IND-CHEM",
        /// A nuclear plant.
        IND_NUCLEAR = "IND-NUCLEAR",
        /// A technical activity.
        TECHNICAL = "TECHNICAL",
        /// Air traffic services.
        ATS = "ATS",
        /// Special equipment is required.
        EQUIPMENT = "EQUIPMENT",
        /// RVSM equipment is required.
        EQUIPMENT_RVSM = "EQUIPMENT-RVSM",
        /// RNAV equipment is required.
        EQUIPMENT_RNAV = "EQUIPMENT-RNAV",
        /// A radio with 8.33 kHz channels is required.
        EQUIPMENT_833 = "EQUIPMENT-833",
        /// A special procedure.
        PROCEDURE = "PROCEDURE",
        /// Model aircraft.
        AIRMODEL = "AIRMODEL",
        /// Winch launches.
        WINCH = "WINCH",
        /// Any other activity.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The type of the path from an airspace vertex to the next
    /// (codeTypeAirspaceVertex).
    CodeTypeAirspaceVertex {
        /// A great circle.
        GRC = "GRC",
        /// A rhumb line.
        RHL = "RHL",
        /// A clockwise arc.
        CWA = "CWA",
        /// A counter-clockwise arc.
        CCA = "CCA",
        /// An arc by edge, given by a point on it.
        ABE = "ABE",
        /// A portion of a geographical border.
        FNT = "FNT",
        /// Any other path.
        OTHER = "OTHER",
    }
}

code_list! {
    /// The type of the path from a vertex of a geographical border to the
    /// next (codeTypeBorderVertex).
    CodeTypeBorderVertex {
        /// A great circle.
        GRC = "GRC",
        /// No path, since this is the last vertex.
        END = "END",
        /// Any other path.
        OTHER = "OTHER",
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
