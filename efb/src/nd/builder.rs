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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::index::{AirspaceIndex, NavAidIndex};
use super::*;

/// Navigation data factory, which is used to build [navigation data].
///
/// [navigation data]: super::NavigationData
#[derive(Default)]
pub struct NavigationDataBuilder {
    airports: HashMap<String, Airport>,
    runways: HashMap<String, Vec<Runway>>,
    airspaces: Vec<Arc<Airspace>>,
    waypoints: Vec<Arc<Waypoint>>,
    terminal_waypoints: TerminalWaypoints,
    territories: HashSet<TerritoryLetters>,
    cycle: Option<AiracCycle>,
    partition_id: u64,
    source_format: Option<SourceFormat>,
    errors: Vec<Error>,
    remarks: Vec<String>,
    contact: Option<Contact>,
}

macro_rules! add_navaid {
    ($self:ident, $t:expr, $territory:expr) => {
        if let Some(territory) = $territory {
            $self.territories.insert(territory);
        }

        if let Some(c) = $t.cycle {
            $self.cycle = Some($self.cycle.map_or(c, |cycle| cycle.max(c)));
        }
    };
}

impl NavigationDataBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn build(mut self) -> NavigationData {
        // add unassigned runways to airports
        self.runways.iter_mut().for_each(|(ident, rwys)| {
            if let Some(arpt) = self.airports.get_mut(ident) {
                arpt.runways.append(rwys);
            }
        });

        // Build spatial index for airspaces
        let airspace_index = AirspaceIndex::new(self.airspaces.iter());

        // Convert airports to Arc and collect
        let airports: Vec<Arc<Airport>> = self.airports.into_values().map(Arc::new).collect();

        // Build spatial index for point-based navaids
        let navaid_index = NavAidIndex::new(airports.iter(), self.waypoints.iter());

        NavigationData {
            airports,
            airspaces: self.airspaces,
            airspace_index,
            navaid_index,
            waypoints: self.waypoints,
            terminal_waypoints: self.terminal_waypoints,
            territories: self.territories.into_iter().collect(),
            cycle: self.cycle,
            partition_id: self.partition_id,
            source_format: self.source_format,
            partitions: HashMap::new(),
            errors: self.errors,
            remarks: self.remarks,
            contact: self.contact,
        }
    }

    pub fn add_airport(&mut self, arpt: Airport) {
        add_navaid!(self, arpt, Some(arpt.icao_ident.territory()));
        self.airports.insert(arpt.ident().to_string(), arpt);
    }

    pub fn add_runway(&mut self, ident: String, rwy: Runway) {
        match self.airports.get_mut(&ident) {
            Some(arpt) => arpt.runways.push(rwy),
            // in case we have already a runway but no airport
            None => self.runways.entry(ident).or_default().push(rwy),
        }
    }

    pub fn add_airspace(&mut self, airspace: Airspace) {
        self.airspaces.push(Arc::new(airspace));
    }

    pub fn add_waypoint(&mut self, wp: Waypoint) {
        add_navaid!(self, wp, wp.territory);
        match &wp.region {
            Region::Enroute => self.waypoints.push(Arc::new(wp)),
            Region::TerminalArea(ident) => {
                let ident = str::from_utf8(ident).expect("ident should be valid UTF-8");
                self.terminal_waypoints
                    .entry(ident.to_string())
                    .or_default()
                    .push(Arc::new(wp));
            }
        }
    }

    pub fn add_error<E>(&mut self, e: E)
    where
        E: Into<Error>,
    {
        self.errors.push(e.into());
    }

    /// Adds a remark of the data supplier.
    pub fn add_remark(&mut self, remark: String) {
        self.remarks.push(remark);
    }

    pub fn with_source<T>(mut self, data: &T) -> Self
    where
        T: Hash + ?Sized,
    {
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        self.partition_id = hasher.finish();
        self
    }

    pub fn with_format(mut self, fmt: SourceFormat) -> Self {
        self.source_format = Some(fmt);
        self
    }

    /// Sets the cycle from the metadata of the source, in place of the latest
    /// cycle of the navaids added so far. `None` keeps that cycle.
    pub fn with_cycle(mut self, cycle: Option<AiracCycle>) -> Self {
        self.cycle = cycle.or(self.cycle);
        self
    }

    /// Sets the contact of the data supplier.
    pub fn with_contact(mut self, contact: Option<Contact>) -> Self {
        self.contact = contact;
        self
    }

    pub(crate) fn with_partition_id(mut self, id: u64) -> Self {
        self.partition_id = id;
        self
    }
}
