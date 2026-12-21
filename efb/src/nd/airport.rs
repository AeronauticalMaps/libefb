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

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::VerticalDistance;
use geo::Point;

use super::*;

#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Airport {
    pub(crate) icao_ident: LocationIndicator,
    // FIXME: The IATA designator and the name may be absent, e.g. in
    // AIXM, and should be `Option`. The `airports` table needs a
    // rebuild for it, which cascades to the runways.
    pub(crate) iata_designator: String,
    pub(crate) name: String,
    pub(crate) coordinate: Point<f64>,
    pub(crate) mag_var: Option<MagneticVariation>,
    pub(crate) elevation: VerticalDistance,
    pub(crate) runways: Vec<Runway>,
    pub(crate) cycle: Option<AiracCycle>,
}

impl Fix for Airport {
    fn ident(&self) -> &str {
        self.icao_ident.as_str()
    }

    fn coordinate(&self) -> Point<f64> {
        self.coordinate
    }

    fn mag_var(&self) -> MagneticVariation {
        self.mag_var.unwrap_or_else(|| self.coordinate.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_published_mag_var() {
        let eddh = Airport {
            icao_ident: LocationIndicator::new("EDDH")
                .expect("EDDH should be a location indicator"),
            iata_designator: "HAM".to_string(),
            name: "HAMBURG".to_string(),
            coordinate: Point::new(9.988228, 53.630389), // (lon, lat)
            mag_var: Some(MagneticVariation::East(4.22)),
            elevation: VerticalDistance::Msl(53),
            runways: Vec::new(),
            cycle: None,
        };

        assert_eq!(eddh.mag_var(), MagneticVariation::East(4.22));
    }
}
