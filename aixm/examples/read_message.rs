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

//! Lists the features of an AIXM message, one line per feature:
//!
//! ```text
//! cargo run -p aixm --example read_message -- <file>
//! ```

use std::env;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::BufReader;

use aixm::{Address, DistanceVertical, Measure, Message, NavaidEquipment, Point};

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("usage: read_message <file>")?;
    let message = aixm::read_message(BufReader::new(File::open(path)?))?;

    for error in message.errors() {
        eprintln!("{error}");
    }

    println!(
        "{} effective {}, {} errors",
        message.version(),
        message.effective_date(),
        message.errors().len()
    );

    let metadata = message.metadata();
    let organisation = metadata.organisation.as_ref();
    println!(
        "{} edition {} of {} by {}",
        text(metadata.title.as_ref()),
        text(metadata.edition.as_ref()),
        code(metadata.reference_date.as_ref()),
        text(organisation.and_then(|organisation| organisation.name.as_ref()))
    );
    if let Some(organisation) = organisation {
        println!(
            "report data errors to {}, {}, {}, {}",
            organisation.phone.join(" or "),
            organisation.email.join(" or "),
            text(organisation.website.as_ref()),
            address(organisation.address.as_ref())
        );
    }

    print_aerodromes(&message);
    print_runways(&message);
    print_navaids(&message);
    print_designated_points(&message);
    print_airspaces(&message);

    Ok(())
}

fn print_aerodromes(message: &Message) {
    for (_, arpt) in message.airport_heliports() {
        let ident = arpt
            .location_indicator_icao
            .as_ref()
            .or(arpt.designator.as_ref());

        println!(
            "{} {} at {}, {}, var {}",
            text(ident),
            text(arpt.name.as_ref()),
            position(arpt.arp),
            measure(arpt.field_elevation.as_ref()),
            arpt.magnetic_variation
                .map_or("-".to_string(), |degrees| degrees.to_string())
        );
    }
}

fn print_runways(message: &Message) {
    for (_, direction) in message.runway_directions() {
        // the direction refers to its runway, which refers to its aerodrome
        let Some(rwy) = direction
            .used_runway
            .as_ref()
            .and_then(|reference| message.runway(reference))
        else {
            continue;
        };

        let aerodrome = rwy
            .associated_airport_heliport
            .as_ref()
            .and_then(|reference| reference.title.as_ref());

        println!(
            "{} {} at {}°, {} {}",
            text(aerodrome),
            text(direction.designator.as_ref()),
            direction
                .magnetic_bearing
                .map_or("-".to_string(), |bearing| bearing.to_string()),
            measure(rwy.nominal_length.as_ref()),
            code(rwy.composition.as_ref())
        );
    }
}

fn print_navaids(message: &Message) {
    for navaid in message.navaids() {
        // the navaid refers to the equipment it consists of
        let equipment: Vec<String> = navaid
            .navaid_equipment
            .iter()
            .filter_map(|component| message.navaid_equipment(&component.the_navaid_equipment))
            .map(|equipment| match equipment {
                NavaidEquipment::VOR(vor) => format!("VOR {}", measure(vor.frequency.as_ref())),
                NavaidEquipment::DME(dme) => format!("DME {}", text(dme.channel.as_ref())),
                NavaidEquipment::NDB(ndb) => format!("NDB {}", measure(ndb.frequency.as_ref())),
                NavaidEquipment::TACAN(tacan) => {
                    format!("TACAN {}", text(tacan.channel.as_ref()))
                }
            })
            .collect();

        println!(
            "{} {} {}: {}",
            text(navaid.designator.as_ref()),
            code(navaid.kind.as_ref()),
            text(navaid.name.as_ref()),
            equipment.join(", ")
        );
    }
}

fn print_designated_points(message: &Message) {
    for point in message.designated_points() {
        println!(
            "{} {} at {}",
            text(point.designator.as_ref()),
            code(point.kind.as_ref()),
            position(point.location)
        );
    }
}

fn print_airspaces(message: &Message) {
    for (_, airspace) in message.airspaces() {
        let class: Vec<String> = airspace
            .class
            .iter()
            .map(|layer| code(layer.classification.as_ref()))
            .collect();

        // a volume has limits of its own or takes them from another airspace
        let volumes: Vec<String> = airspace
            .geometry_component
            .iter()
            .filter_map(|component| component.the_airspace_volume.as_ref())
            .map(|volume| match &volume.contributor_airspace {
                Some(dependency) => format!(
                    "from {}",
                    text(
                        dependency
                            .the_airspace
                            .as_ref()
                            .and_then(|reference| reference.title.as_ref())
                    )
                ),
                None => format!(
                    "{} {} – {} {}",
                    limit(volume.lower_limit.as_ref()),
                    code(volume.lower_limit_reference.as_ref()),
                    limit(volume.upper_limit.as_ref()),
                    code(volume.upper_limit_reference.as_ref())
                ),
            })
            .collect();

        println!(
            "{} {} {} class {}: {}",
            text(airspace.designator.as_ref()),
            code(airspace.kind.as_ref()),
            text(airspace.name.as_ref()),
            class.join("/"),
            volumes.join(", ")
        );
    }
}

fn address(address: Option<&Address>) -> String {
    let Some(address) = address else {
        return "-".to_string();
    };

    let lines: Vec<&str> = address
        .delivery_point
        .iter()
        .chain(&address.postal_code)
        .chain(&address.city)
        .chain(&address.administrative_area)
        .chain(&address.country)
        .map(String::as_str)
        .collect();
    lines.join(", ")
}

fn limit(limit: Option<&DistanceVertical>) -> String {
    match limit {
        Some(DistanceVertical::Value(value)) => measure(Some(value)),
        Some(special) => format!("{special:?}").to_uppercase(),
        None => "-".to_string(),
    }
}

fn text(value: Option<&String>) -> &str {
    value.map_or("-", String::as_str)
}

fn code(value: Option<&impl fmt::Display>) -> String {
    value.map_or("-".to_string(), |code| code.to_string())
}

fn position(point: Option<Point>) -> String {
    point.map_or("-".to_string(), |point| {
        format!("{:.4}, {:.4}", point.latitude, point.longitude)
    })
}

fn measure<U: fmt::Display>(measure: Option<&Measure<U>>) -> String {
    measure.map_or("-".to_string(), |measure| {
        format!("{} {}", measure.value, measure.uom)
    })
}
