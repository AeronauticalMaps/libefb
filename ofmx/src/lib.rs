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

//! OFMX parser.
//!
//! This crate reads OFMX 0.1 and 0.2 snapshots, the exchange format of
//! [open flightmaps] that is forked from AIXM 4.5, as a stream and
//! provides the supported features as structures that follow the
//! [OFMX schema].
//!
//! [`read_snapshot`] reads an `OFMX-Snapshot` into a [`Snapshot`]. An
//! invalid record doesn't fail the snapshot but is listed in
//! [`Snapshot::errors`].
//!
//! [open flightmaps]: https://www.openflightmaps.org
//! [OFMX schema]: https://gitlab.com/openflightmaps/ofmx
//!
//! # Examples
//!
//! Lets read a snapshot with one designated point and print its position:
//!
//! ```
//! # fn main() -> Result<(), ofmx::Error> {
//! let xml = r#"
//!     <OFMX-Snapshot version="0.2" effective="2026-11-22T19:44:36Z">
//!         <Dpn>
//!             <DpnUid region="EKDK">
//!                 <codeId>TUBORG</codeId>
//!                 <geoLat>55.71527778N</geoLat>
//!                 <geoLong>012.59888889E</geoLong>
//!             </DpnUid>
//!             <codeDatum>WGE</codeDatum>
//!             <codeType>VFR-MRP</codeType>
//!         </Dpn>
//!     </OFMX-Snapshot>"#;
//!
//! let snapshot = ofmx::read_snapshot(xml.as_bytes())?;
//!
//! for point in snapshot.designated_points() {
//!     let uid = &point.dpn_uid;
//!     let code_id = uid.code_id.as_deref().unwrap_or_default();
//!     if let (Some(lat), Some(long)) = (uid.geo_lat, uid.geo_long) {
//!         println!("{code_id} at {lat}, {long}");
//!     }
//! }
//! // => "TUBORG at 55.71527778, 12.59888889"
//! # Ok(())
//! # }
//! ```

mod codes;
mod error;
mod features;
mod snapshot;
mod stream;

pub use codes::{
    CodeActivity, CodeClassAs, CodeClassNdb, CodeCompositionSfc, CodeDatum, CodeDayPeriod,
    CodeDistVer, CodeTypeAdHp, CodeTypeAirspaceVertex, CodeTypeAs, CodeTypeBorderVertex,
    CodeTypeDeclDistRwy, CodeTypeDesigPt, CodeTypeVor, UomDistHorz, UomDistVer, UomElev, UomFreq,
};
pub use error::Error;
pub use features::{
    AhpUid, AirportHeliport, Airspace, AirspaceBorder, AirspaceBorderVertex,
    AirspaceCircularVertex, AirspaceDerivedGeometry, AseUid, DesignatedPoint, GbrUid,
    GeographicalBorder, GeographicalBorderVertex, PointUid, RddUid, RdnUid, Runway,
    RunwayDeclaredDistance, RunwayDirection, RwyUid, DME, NDB, TACAN, VOR,
};
pub use snapshot::{read_snapshot, Snapshot, Version};
