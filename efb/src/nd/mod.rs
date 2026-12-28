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

//! Navigation Data.

use std::collections::HashMap;
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use log::{debug, trace, warn};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use geo::{Contains, Point, Rect};
use rstar::AABB;

use crate::error::Error;
use crate::measurements::Length;
use crate::MagneticVariation;

mod airac_cycle;
mod airport;
mod airspace;
mod builder;
mod convert;
mod fix;
mod index;
mod location;
mod metadata;
mod navaid;
mod runway;
mod waypoint;

#[cfg(feature = "sqlite")]
pub mod db;

pub use airac_cycle::{AiracCycle, CycleValidity};
pub use airport::Airport;
pub use airspace::{Airspace, AirspaceActivity, AirspaceClassification, AirspaceType};
pub use fix::Fix;
pub use location::{LocationIndicator, TerritoryLetters};
pub use metadata::Contact;
pub use navaid::NavAid;
pub use runway::*;
pub use waypoint::*;

pub use arinc424::Version as A424Version;

pub(crate) use builder::NavigationDataBuilder;
pub(crate) use index::{AirspaceIndex, NavAidIndex};

/// The file format from which navigation data was parsed.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum SourceFormat {
    /// ARINC 424 navigation data of the version.
    A424(A424Version),
    /// OpenAir airspace format.
    OpenAir,
    /// AIXM 5.x navigation data.
    Aixm,
}

impl fmt::Display for SourceFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceFormat::A424(A424Version::V17) => write!(f, "ARINC 424-17"),
            SourceFormat::A424(A424Version::V18) => write!(f, "ARINC 424-18"),
            SourceFormat::A424(A424Version::V23) => write!(f, "ARINC 424-23"),
            SourceFormat::OpenAir => write!(f, "OpenAir"),
            SourceFormat::Aixm => write!(f, "AIXM"),
        }
    }
}

type TerminalWaypoints = HashMap<String, Vec<Arc<Waypoint>>>;

/// An airspace or navaid of the navigation data.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NavigationItem<'a> {
    Airspace(&'a Airspace),
    NavAid(&'a NavAid),
}

/// The results of a spatial query, yielded lazily from the spatial index.
#[derive(Clone, Debug)]
struct NavigationItems<A, N> {
    airspaces: A,
    navaids: N,
}

impl<'a, A, N> Iterator for NavigationItems<A, N>
where
    A: Iterator<Item = &'a Airspace>,
    N: Iterator<Item = &'a NavAid>,
{
    type Item = NavigationItem<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.airspaces
            .next()
            .map(NavigationItem::Airspace)
            .or_else(|| self.navaids.next().map(NavigationItem::NavAid))
    }
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct NavigationData {
    airports: Vec<Arc<Airport>>,
    airspaces: Vec<Arc<Airspace>>,
    #[cfg_attr(feature = "serde", serde(skip))]
    airspace_index: AirspaceIndex,
    #[cfg_attr(feature = "serde", serde(skip))]
    navaid_index: NavAidIndex,
    waypoints: Vec<Arc<Waypoint>>,
    terminal_waypoints: TerminalWaypoints,
    territories: Vec<TerritoryLetters>,
    cycle: Option<AiracCycle>,
    partition_id: u64,
    source_format: Option<SourceFormat>,
    partitions: HashMap<u64, NavigationData>,
    errors: Vec<Error>,
    remarks: Vec<String>,
    contact: Option<Contact>,
}

impl NavigationData {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a factory to build navigation data.
    pub(super) fn builder() -> NavigationDataBuilder {
        NavigationDataBuilder::new()
    }

    /// The countries and territories covered by the navigation data.
    pub fn territories(&self) -> &[TerritoryLetters] {
        self.territories.as_slice()
    }

    /// Returns the AIRAC cycle of the navigation data.
    ///
    /// The cycle is taken from the metadata of the source. If the source has
    /// none, it is the latest cycle within the navaids.
    pub fn cycle(&self) -> Option<&AiracCycle> {
        self.cycle.as_ref()
    }

    /// Returns the [format] from which the navigation data was created.
    ///
    /// Returns `None` if the navigation data was created from multiple sources.
    ///
    /// [format]: SourceFormat
    pub fn source_format(&self) -> Option<SourceFormat> {
        let mut formats = std::iter::once(self.source_format)
            .chain(self.partitions.values().map(|p| p.source_format))
            .flatten();

        let first = formats.next()?;
        if formats.all(|f| f == first) {
            Some(first)
        } else {
            None
        }
    }

    /// Returns the identifier of the navigation data.
    pub fn partition_id(&self) -> u64 {
        self.partition_id
    }

    /// Returns `true` if there are no navigation data.
    pub fn is_empty(&self) -> bool {
        self.airports.is_empty()
            && self.airspaces.is_empty()
            && self.waypoints.is_empty()
            && self.terminal_waypoints.is_empty()
            && self.partitions.values().all(NavigationData::is_empty)
    }

    /// Returns all navigation items within the radius around the point.
    ///
    /// Performs a spatial query that:
    /// - Finds airspaces whose polygons contain the point (2D containment)
    /// - Finds airports and waypoints within the specified radius
    ///
    /// Vertical bounds (floor and ceiling) of airspaces are not checked.
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::nd::{Fix, NavigationData, NavigationItem};
    /// # use efb::measurements::Length;
    /// # use geo::Point;
    /// # fn nearby(nd: &NavigationData) {
    /// let position = Point::new(9.99, 53.63); // (lon, lat)
    ///
    /// for item in nd.at(&position, Length::nm(10.0)) {
    ///     match item {
    ///         NavigationItem::Airspace(airspace) => println!("Airspace: {}", airspace.name),
    ///         NavigationItem::NavAid(navaid) => println!("Navaid: {}", navaid.ident()),
    ///     }
    /// }
    /// # }
    /// ```
    pub fn at(
        &self,
        point: &Point<f64>,
        radius: Length,
    ) -> impl Iterator<Item = NavigationItem<'_>> + '_ {
        let point = *point;
        let airspaces = self
            .airspace_index
            .at(point.x(), point.y())
            .filter(move |airspace| airspace.polygon.contains(&point))
            .map(Arc::as_ref);
        let navaids = self.navaid_index.within_radius(&point, radius);

        NavigationItems { airspaces, navaids }
    }

    /// Returns all navigation items within the bounding box.
    ///
    /// This includes airspaces which are also just intersecting the bounding box
    /// and are only partially within it.
    pub fn within(&self, bounds: &Rect<f64>) -> impl Iterator<Item = NavigationItem<'_>> + '_ {
        let envelope = AABB::from_corners(bounds.min().into(), bounds.max().into());
        let airspaces = self
            .airspace_index
            .within_envelope(&envelope)
            .map(Arc::as_ref);
        let navaids = self.navaid_index.within_envelope(&envelope);

        NavigationItems { airspaces, navaids }
    }

    /// Returns airspaces whose bounding boxes intersect the given envelope.
    pub(crate) fn airspaces_within(&self, envelope: &AABB<Point<f64>>) -> Vec<Arc<Airspace>> {
        self.airspace_index
            .within_envelope(envelope)
            .cloned()
            .collect()
    }

    /// Searches for a navigation aid by identifier.
    ///
    /// Searches waypoints first, then airports. Returns the first match found.
    /// The search is case-sensitive and does not perform partial matching.
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::prelude::*;
    /// # fn search(nd: &NavigationData) -> Result<(), Error> {
    /// // Search for Hamburg airport
    /// match nd.find("EDDH") {
    ///     Some(navaid) => println!("Found: {}", navaid.ident()),
    ///     None => return Err(Error::UnknownIdent("EDDH".to_string())),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn find(&self, ident: &str) -> Option<NavAid> {
        let result = self
            .waypoints()
            .find(|&wp| wp.ident() == ident)
            .map(|wp| NavAid::Waypoint(Arc::clone(wp)))
            .or(self
                .airports()
                .find(|&arpt| arpt.ident() == ident)
                .map(|arpt| NavAid::Airport(Arc::clone(arpt))));

        match &result {
            Some(navaid) => trace!("found navaid for ident {:?}: {}", ident, navaid.ident()),
            None => trace!("no navaid found for ident {:?}", ident),
        }

        result
    }

    /// Searches for a waypoint within a terminal area.
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::prelude::*;
    /// # fn search(nd: &NavigationData) {
    /// // Find visual reporting point N1 (NOVEMBER 1) in the EDDH terminal area
    /// if let Some(waypoint) = nd.find_terminal_waypoint("EDDH", "N1") {
    ///     println!("Found VRP: {}", waypoint.ident());
    /// }
    /// # }
    /// ```
    pub fn find_terminal_waypoint(&self, airport_ident: &str, fix_ident: &str) -> Option<NavAid> {
        let result = self
            .terminal_waypoints(airport_ident)
            .find(|&wp| wp.fix_ident == fix_ident)
            .map(|wp| NavAid::Waypoint(Arc::clone(wp)));

        match &result {
            Some(_) => trace!("found terminal waypoint {} at {}", fix_ident, airport_ident),
            None => trace!(
                "no terminal waypoint {} found at {}",
                fix_ident,
                airport_ident
            ),
        }

        result
    }

    /// Filters navigation aids by identifier prefix.
    ///
    /// Returns all navigation aids whose [ident] starts with the given prefix,
    /// including navaids from appended [partitions]. The match is
    /// case-sensitive.
    ///
    /// See [`filter_inbetween`] for a spatially constrained variant.
    ///
    /// [ident]: Fix::ident
    /// [partitions]: Self::append
    /// [`filter_inbetween`]: Self::filter_inbetween
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::nd::{NavigationData, Fix};
    /// # fn search(nd: &NavigationData) {
    /// let matches: Vec<_> = nd.filter("EDD").collect();
    /// for navaid in &matches {
    ///     println!("{}", navaid.ident());
    /// }
    /// # }
    /// ```
    pub fn filter<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = NavAid> + 'a {
        self.navaids()
            .filter(move |navaid| navaid.ident().starts_with(prefix))
    }

    /// Filters navigation aids by prefix between two points.
    ///
    /// Returns all navigation aids within an axis-aligned bounding box between
    /// `a` and `b` whose [ident] starts with `prefix`. The two reference fixes
    /// themselves are excluded from the results.
    ///
    /// Terminal waypoints associated with `a` and `b` are included in
    /// the search.
    ///
    /// See [`filter`] for an unbounded variant.
    ///
    /// [ident]: Fix::ident
    /// [`filter`]: Self::filter
    ///
    /// # Examples
    ///
    /// ```
    /// # use efb::nd::{NavigationData, Fix};
    /// # fn search(nd: &NavigationData) -> Option<()> {
    /// let ham = nd.find("EDDH")?;
    /// let muc = nd.find("EDDM")?;
    ///
    /// let matches: Vec<_> = nd.filter_inbetween("EDD", &ham, &muc).collect();
    /// for navaid in &matches {
    ///     println!("{}", navaid.ident());
    /// }
    /// # Some(())
    /// # }
    /// ```
    pub fn filter_inbetween<'a>(
        &'a self,
        prefix: &'a str,
        a: &'a NavAid,
        b: &'a NavAid,
    ) -> impl Iterator<Item = NavAid> + 'a {
        let point_a = a.coordinate();
        let point_b = b.coordinate();

        // TODO: Offset BBox by few NM to get larger enclosing area.
        let min_x = point_a.x().min(point_b.x());
        let max_x = point_a.x().max(point_b.x());
        let min_y = point_a.y().min(point_b.y());
        let max_y = point_a.y().max(point_b.y());

        let terminal_waypoints = self
            .terminal_waypoints(a.ident())
            .chain(self.terminal_waypoints(b.ident()))
            .map(|wp| NavAid::Waypoint(Arc::clone(wp)));

        self.navaids()
            .chain(terminal_waypoints)
            .filter(move |navaid| {
                let c = navaid.coordinate();
                (navaid != a && navaid != b)
                    && c.x() >= min_x
                    && c.x() <= max_x
                    && c.y() >= min_y
                    && c.y() <= max_y
                    && navaid.ident().starts_with(prefix)
            })
    }

    /// Appends other navigation data.
    ///
    /// The other navigation data can be [removed] using it's [partition ID].
    ///
    /// [removed]: Self::remove
    /// [partition ID]: Self::partition_id
    pub fn append(&mut self, other: NavigationData) {
        let id = other.partition_id();
        debug!("appending navigation data partition {}", id);
        self.partitions.insert(id, other);
        debug!(
            "navigation data now has {} partition(s)",
            self.partitions.len()
        );
        self.reindex();
    }

    /// Concatenates other navigation data.
    ///
    /// Unlike [`append`] this method can be used to append multiple partitions
    /// since the spatial index is only reindexed after all partitions are add.
    ///
    /// [`append`]: Self::append
    pub fn concat(&mut self, other: Vec<NavigationData>) {
        for nd in other {
            let id = nd.partition_id();
            debug!("appending navigation data partition {}", id);
            self.partitions.insert(id, nd);
        }
        debug!(
            "navigation data now has {} partition(s)",
            self.partitions.len()
        );
        self.reindex();
    }

    /// Removes the navigation data partition.
    pub fn remove(&mut self, partition_id: &u64) {
        if self.partitions.remove(partition_id).is_some() {
            debug!("removed navigation data partition {}", partition_id);
            self.reindex();
        } else {
            warn!("attempted to remove unknown partition {}", partition_id);
        }
    }

    /// Indexes the navigation data partitions.
    fn reindex(&mut self) {
        self.airspace_index = AirspaceIndex::new(self.airspaces());
        self.navaid_index = NavAidIndex::new(self.airports(), self.waypoints());
    }

    /// Returns the IDs of the expired navigation data partitions.
    pub fn expired_partitions(&self) -> Vec<u64> {
        let expired: Vec<u64> = self
            .partitions
            .iter()
            .filter_map(|(&id, nd)| {
                nd.cycle
                    .and_then(|cycle| cycle.now_valid())
                    .filter(|&validity| validity == CycleValidity::Expired)
                    .map(|_| id)
            })
            .collect();

        if !expired.is_empty() {
            warn!(
                "{} navigation data partition(s) expired: {:?}",
                expired.len(),
                expired
            );
        }

        expired
    }

    /// Returns all possible data errors.
    pub fn errors(&self) -> &[Error] {
        &self.errors
    }

    /// Returns the remarks of the data supplier, e.g. where to report data
    /// errors.
    pub fn remarks(&self) -> &[String] {
        &self.remarks
    }

    /// Returns the contact of the data supplier.
    pub fn contact(&self) -> Option<&Contact> {
        self.contact.as_ref()
    }

    fn navaids(&self) -> impl Iterator<Item = NavAid> + '_ {
        self.airports()
            .map(|arpt| NavAid::Airport(Arc::clone(arpt)))
            .chain(self.waypoints().map(|wp| NavAid::Waypoint(Arc::clone(wp))))
    }

    pub(crate) fn airports(&self) -> impl Iterator<Item = &Arc<Airport>> {
        self.airports.iter().chain(
            self.partitions
                .values()
                .flat_map(|partition| partition.airports.iter()),
        )
    }

    pub(crate) fn airspaces(&self) -> impl Iterator<Item = &Arc<Airspace>> {
        self.airspaces.iter().chain(
            self.partitions
                .values()
                .flat_map(|partition| partition.airspaces.iter()),
        )
    }

    pub(crate) fn waypoints(&self) -> impl Iterator<Item = &Arc<Waypoint>> {
        self.waypoints.iter().chain(
            self.partitions
                .values()
                .flat_map(|partition| partition.waypoints.iter()),
        )
    }

    pub(crate) fn terminal_waypoints<'a>(
        &'a self,
        ident: &'a str,
    ) -> impl Iterator<Item = &'a Arc<Waypoint>> + 'a {
        self.terminal_waypoints
            .get(ident)
            .into_iter()
            .flatten()
            .chain(
                self.partitions
                    .values()
                    .filter_map(move |partition| partition.terminal_waypoints.get(ident))
                    .flatten(),
            )
    }
}

#[cfg(test)]
mod tests {
    use crate::VerticalDistance;

    use super::*;

    // records with airports EDDB, EDDF, EDDH, EDDK, EDDM, EDDW and TMA Bremen A
    const RECORDS: &[u8] = br#"
SEURP EDDBEDA        0        N N52210733E013294581E003000156                   P    MWGE    BERLIN-BRANDENBURG            472082603
SEURP EDDEEDA        0        N N50584732E010572918E002001034                   P    MWGE    ERFURT-WEIMAR                 399672603
SEURP EDDFEDA        0        N N50004700E008313700E003000363                   P    MWGE    FRANKFURT MAIN                240442603
SEURP EDDHEDA        0        N N53374900E009591762E002000053                   P    MWGE    HAMBURG                       360322603
SEURP EDDKEDA        0        N N50515730E007083388E002000300                   P    MWGE    KOLN/BONN                     186262603
SEURP EDDMEDA        0        N N48211362E011470991E003001487                   P    MWGE    MUNCHEN                       424672603
SEURP EDDNEDA        0        N N49295532E011044083E003001044                   P    MWGE    NURNBERG                      408622603
SEURP EDDWEDA        0        N N53025064E008471229E002000014                   P    MWGE    BREMEN                        248572603
SEURUCEDKED54A      00100B    G N53060400E008583000                              01500MFL065MTMA BREMEN A                  254082603
SEURUCEDKED54A      00110     G N53061000E009044500                                                                        254092603
SEURUCEDKED54A      00120     G N52581300E009050400                                                                        254102603
SEURUCEDKED54A      00130     G N52580800E008585600                                                                        254112603
SEURUCEDKED54A      00140     GEN53060400E008583000                                                                        254122603
"#;

    fn navigation_data() -> NavigationData {
        NavigationData::try_from_arinc424(RECORDS, A424Version::V23)
            .expect("ARINC records should parse")
    }

    const HEADER: &str = "HDR01FAACIFP18      001P013203971602513  04-DEC-202519:32:42  U.S.A. DOT FAA                                                F05D470A";
    const EDDH: &str = "SEURP EDDHEDA        0        N N53374900E009591762E002000053                   P    MWGE    HAMBURG                       360320804";
    const EDDB: &str = "SEURP EDDBEDA        0        N N52210733E013294581E003000156                   P    MWGE    BERLIN-BRANDENBURG            472082409";

    #[test]
    fn takes_cycle_from_header() {
        let records = [HEADER, EDDH, EDDB].join("\n");
        let nd = NavigationData::try_from_arinc424(records.as_bytes(), A424Version::V18)
            .expect("ARINC records should parse");

        assert!(nd.errors().is_empty());
        assert_eq!(nd.cycle(), Some(&AiracCycle::new(25, 13)));
    }

    #[test]
    fn takes_supplier_name_from_header() {
        let nd = NavigationData::try_from_arinc424(HEADER.as_bytes(), A424Version::V18)
            .expect("ARINC records should parse");

        assert_eq!(
            nd.contact(),
            Some(&Contact {
                name: Some(String::from("U.S.A. DOT FAA")),
                ..Default::default()
            })
        );
    }

    #[test]
    fn takes_latest_cycle_of_records_without_header() {
        let records = [EDDB, EDDH].join("\n");
        let nd = NavigationData::try_from_arinc424(records.as_bytes(), A424Version::V23)
            .expect("ARINC records should parse");

        assert_eq!(nd.cycle(), Some(&AiracCycle::new(24, 9)));
    }

    #[test]
    fn takes_remarks_from_header() {
        let header_2 = "HDR02                                 FEDERAL AVIATION ADMINISTRATION                                                               ";
        let blank_header = format!("{:<132}", "HDR03");
        let header_5 = "HDR05                                 REPORT DATA ERRORS TO FAA                 TEL 800 638 8972                                    ";
        let records = [HEADER, header_2, &blank_header, header_5, EDDH].join("\n");
        let nd = NavigationData::try_from_arinc424(records.as_bytes(), A424Version::V18)
            .expect("ARINC records should parse");

        assert!(nd.errors().is_empty());
        assert_eq!(
            nd.remarks(),
            [
                "FEDERAL AVIATION ADMINISTRATION",
                "REPORT DATA ERRORS TO FAA TEL 800 638 8972"
            ]
        );
    }

    #[test]
    fn airspace_at_point() {
        // check points in- and outside of TMA Bremen A
        let inside = coord!(53.03759, 9.00533);
        let outside = coord!(53.04892, 8.90907);

        let nd = navigation_data();
        let airspaces_at = |point| -> Vec<_> {
            nd.at(&point, Length::nm(1.0))
                .filter(|item| matches!(item, NavigationItem::Airspace(_)))
                .collect()
        };

        assert_eq!(
            airspaces_at(inside),
            vec![NavigationItem::Airspace(&nd.airspaces[0])]
        );
        assert!(airspaces_at(outside).is_empty());
    }

    #[test]
    fn navaids_within_radius() {
        let mut builder = NavigationData::builder();

        // Add an airport
        builder.add_airport(Airport {
            icao_ident: LocationIndicator::new("EDDH")
                .expect("EDDH should be a location indicator"),
            iata_designator: "HAM".to_string(),
            name: "Hamburg".to_string(),
            coordinate: Point::new(9.99, 53.63), // (lon, lat)
            mag_var: None,
            elevation: VerticalDistance::Gnd,
            runways: vec![],
            cycle: None,
        });

        // Add a waypoint nearby
        builder.add_waypoint(Waypoint {
            fix_ident: "DHN1".to_string(),
            desc: "Delta November 1".to_string(),
            usage: WaypointUsage::VFROnly,
            coordinate: Point::new(9.95, 53.60), // (lon, lat)
            mag_var: None,
            region: Region::Enroute,
            territory: None,
            cycle: None,
        });

        // Add a waypoint far away
        builder.add_waypoint(Waypoint {
            fix_ident: "FAR1".to_string(),
            desc: "Far Away".to_string(),
            usage: WaypointUsage::Unknown,
            coordinate: Point::new(10.5, 54.5), // (lon, lat)
            mag_var: None,
            region: Region::Enroute,
            territory: None,
            cycle: None,
        });

        let nd = builder.build();
        let center = Point::new(9.97, 53.62); // (lon, lat)

        let navaid_count = |radius| {
            nd.at(&center, radius)
                .filter(|item| matches!(item, NavigationItem::NavAid(_)))
                .count()
        };

        // Small radius - should find airport and nearby waypoint
        assert_eq!(navaid_count(Length::nm(5.0)), 2);

        // Large radius - should find everything
        assert_eq!(navaid_count(Length::nm(100.0)), 3);
    }

    #[test]
    fn filter_by_prefix() {
        let nd = navigation_data();

        let mut results: Vec<_> = nd.filter("EDD").collect();
        results.sort_by(|a, b| a.ident().cmp(&b.ident()));
        assert_eq!(results.len(), 8);
        assert_eq!(results[0].ident(), "EDDB");
        assert_eq!(results[1].ident(), "EDDE");
        assert_eq!(results[2].ident(), "EDDF");
        assert_eq!(results[3].ident(), "EDDH");

        assert_eq!(nd.filter("LFPG").count(), 0);
        assert_eq!(nd.filter("EDDH").count(), 1);
    }

    #[test]
    fn filter_across_partitions() {
        let mut nd = navigation_data();
        let partition = NavigationData::try_from_arinc424(b"SEURP EDDSEDA        0        N N48412356E009131907E002001276                   P    MWGE    STUTTGART                     295502603", A424Version::V23).expect("ARINC record should parse");
        nd.append(partition);

        let results: Vec<_> = nd.filter("EDD").collect();
        assert_eq!(results.len(), 9);
    }

    #[test]
    fn filter_inbetween_spatial() {
        let nd = navigation_data();
        let ham = nd.find("EDDH").expect("EDDH should be in test data");
        let muc = nd.find("EDDM").expect("EDDM should be in test data");

        let mut results: Vec<_> = nd.filter_inbetween("EDD", &ham, &muc).collect();
        results.sort_by(|a, b| a.ident().cmp(&b.ident()));

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].ident(), "EDDE");
        assert_eq!(results[1].ident(), "EDDN");
        assert_eq!(nd.filter_inbetween("LEM", &ham, &muc).count(), 0);
    }
}
