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

use std::io::BufRead;

use quick_xml::events::{BytesStart, Event};

use crate::stream::{owned, Stream};
use crate::Error;

mod airport_heliport;
mod airspace;
mod designated_point;
mod geographical_border;
mod navaid;
mod runway;

pub use airport_heliport::{AhpUid, AirportHeliport};
pub use airspace::{
    Airspace, AirspaceBorder, AirspaceBorderVertex, AirspaceCircularVertex,
    AirspaceDerivedGeometry, AseUid,
};
pub use designated_point::DesignatedPoint;
pub use geographical_border::{GbrUid, GeographicalBorder, GeographicalBorderVertex};
pub use navaid::{DME, NDB, TACAN, VOR};
pub use runway::{RddUid, RdnUid, Runway, RunwayDeclaredDistance, RunwayDirection, RwyUid};

/// The UID of a point feature, e.g. a `DpnUid` or `VorUid`, which
/// identifies the feature by its code and position.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct PointUid {
    /// The coded identifier (`codeId`), e.g. AAL.
    pub code_id: Option<String>,
    /// The latitude in degrees, north positive (`geoLat`).
    pub geo_lat: Option<f64>,
    /// The longitude in degrees, east positive (`geoLong`).
    pub geo_long: Option<f64>,
}

impl PointUid {
    /// Reads the UID `element` up to its end tag. The start tag must be
    /// the last event read.
    fn read<R: BufRead>(stream: &mut Stream<R>, element: &BytesStart) -> Result<Self, Error> {
        let mut uid = Self::default();

        read_children(stream, element, |stream, child| {
            match child.local_name().as_ref() {
                "codeId" => uid.code_id = stream.read_optional_text(child, owned)?,
                "geoLat" => uid.geo_lat = stream.read_optional_text(child, geo_lat)?,
                "geoLong" => uid.geo_long = stream.read_optional_text(child, geo_long)?,
                _ => stream.skip(child)?,
            }
            Ok(())
        })?;

        Ok(uid)
    }
}

/// Names the feature in a record error, e.g. "Vor AAL: ...".
fn name_record_error(e: Error, feature: &str, name: Option<&str>) -> Error {
    match e {
        Error::InvalidRecord(message) => {
            Error::InvalidRecord(format!("{feature} {}: {message}", name.unwrap_or_default()))
        }
        e => e,
    }
}

/// Parses a decimal value, e.g. a `valFreq`.
fn decimal(text: &str) -> Result<f64, Error> {
    text.parse()
        .map_err(|_| Error::InvalidRecord(format!("{text:?} is not a decimal")))
}

/// Reads the children of `element` up to its end tag. `read_child` is
/// called with the start tag of each child and must read the child up to
/// its end tag. The start tag of `element` must be the last event read.
///
/// An [`Error::InvalidRecord`] of a child is returned only after the
/// whole element is read, so the reader can continue with the next
/// feature.
pub(crate) fn read_children<R: BufRead>(
    stream: &mut Stream<R>,
    element: &BytesStart,
    mut read_child: impl FnMut(&mut Stream<R>, &BytesStart) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut buf = Vec::new();
    let mut record_error = None;

    loop {
        buf.clear();
        match stream.read_event_into(&mut buf)? {
            Event::Start(child) => {
                keep_record_error(read_child(stream, &child), &mut record_error)?;
            }
            Event::End(_) => break,
            Event::Eof => {
                let name = element.local_name();
                return Err(Error::InvalidXml(format!(
                    "{} is not closed",
                    name.as_ref()
                )));
            }
            _ => {}
        }
    }

    match record_error {
        Some(message) => Err(Error::InvalidRecord(message)),
        None => Ok(()),
    }
}

/// Stores the message of a record error in `record_error` unless one is
/// already stored, and passes on every other error. This lets a reader
/// continue up to the end of its record after an invalid value.
fn keep_record_error<T>(
    result: Result<T, Error>,
    record_error: &mut Option<String>,
) -> Result<Option<T>, Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Error::InvalidRecord(message)) => {
            record_error.get_or_insert(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/////////////////////////////////////////////////////////////////////////////
// Coordinates
/////////////////////////////////////////////////////////////////////////////

/// Parses a `geoLat` into degrees, north positive.
fn geo_lat(text: &str) -> Result<f64, Error> {
    coordinate(text, 2, 90.0, b'N', b'S')
}

/// Parses a `geoLong` into degrees, east positive.
fn geo_long(text: &str) -> Result<f64, Error> {
    coordinate(text, 3, 180.0, b'E', b'W')
}

/// Parses a coordinate with `degree_digits` digits of degrees and a
/// hemisphere letter, e.g. the latitude `57.12166667N`.
///
/// OFMX writes decimal degrees, but AIXM 4.5, which it is forked from,
/// also allows degrees and minutes (`5707.3N`) or degrees, minutes and
/// seconds (`570718.00N`), each with a decimal fraction. The number of
/// digits before the decimal point tells the forms apart, and a
/// coordinate is plausible only with minutes and seconds below 60 and
/// degrees up to `max`.
fn coordinate(
    text: &str,
    degree_digits: usize,
    max: f64,
    positive: u8,
    negative: u8,
) -> Result<f64, Error> {
    let invalid = || Error::InvalidRecord(format!("{text:?} is not a coordinate"));

    let (number, sign) = match text.as_bytes().split_last() {
        Some((&hemisphere, number)) if hemisphere == positive => (number, 1.0),
        Some((&hemisphere, number)) if hemisphere == negative => (number, -1.0),
        _ => return Err(invalid()),
    };

    // f64::parse accepts signs, exponents and "inf", which no coordinate
    // has
    if !number.iter().all(|&b| b.is_ascii_digit() || b == b'.') {
        return Err(invalid());
    }

    let integer_digits = number.iter().take_while(|b| b.is_ascii_digit()).count();
    // the number is ASCII digits and dots, so it is valid UTF-8
    let value: f64 = std::str::from_utf8(number)
        .ok()
        .and_then(|number| number.parse().ok())
        .ok_or_else(invalid)?;

    let (degrees, minutes, seconds) = match integer_digits.checked_sub(degree_digits) {
        Some(0) => (value, 0.0, 0.0),
        Some(2) => ((value / 100.0).trunc(), value % 100.0, 0.0),
        Some(4) => (
            (value / 10_000.0).trunc(),
            (value / 100.0).trunc() % 100.0,
            value % 100.0,
        ),
        _ => return Err(invalid()),
    };

    let degrees = degrees + minutes / 60.0 + seconds / 3600.0;

    if minutes >= 60.0 || seconds >= 60.0 || degrees > max {
        return Err(invalid());
    }

    Ok(sign * degrees)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Reads the first element of `xml` with `read`, e.g. with
    /// `VOR::read`.
    pub(crate) fn read<'x, T>(
        xml: &'x str,
        read: impl FnOnce(&mut Stream<&'x [u8]>, &BytesStart) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut stream = Stream::new(xml.as_bytes());
        let mut buf = Vec::new();

        loop {
            buf.clear();
            if let Event::Start(element) = stream.read_event_into(&mut buf)? {
                return read(&mut stream, &element);
            }
        }
    }

    #[test]
    fn parses_decimal_degrees() {
        assert_eq!(geo_lat("57.12166667N"), Ok(57.12166667));
        assert_eq!(geo_long("009.23194444E"), Ok(9.23194444));
        assert_eq!(geo_lat("90S"), Ok(-90.0));
        assert_eq!(geo_long("180.0W"), Ok(-180.0));
    }

    #[test]
    fn parses_degrees_and_minutes() {
        assert_eq!(geo_lat("5707.5N"), Ok(57.125));
        assert_eq!(geo_long("00930W"), Ok(-9.5));
    }

    #[test]
    fn parses_degrees_minutes_and_seconds() {
        assert_eq!(geo_lat("571556.25N"), Ok(57.265625));
        assert_eq!(geo_long("0094500W"), Ok(-9.75));
    }

    #[test]
    fn rejects_implausible_coordinates() {
        for latitude in [
            "91.0N", "5760N", "570760N", "57.5", "57.5E", "-57.5N", "5.5N", "1e1N",
        ] {
            assert!(geo_lat(latitude).is_err(), "{latitude} should be rejected");
        }

        for longitude in ["180.5E", "9.5E", "18100E", "009.5N"] {
            assert!(
                geo_long(longitude).is_err(),
                "{longitude} should be rejected"
            );
        }
    }
}
