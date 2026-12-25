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

use chrono::{DateTime, NaiveDate, Utc};
use quick_xml::events::{BytesStart, Event};

use crate::stream::{attribute, owned, Stream};
use crate::timeslice::ValidTime;
use crate::Error;

/// Metadata of the data set in a message (`messageMetadata`), which is
/// encoded as `MD_Metadata` of ISO 19139.
#[derive(Clone, Eq, PartialEq, Debug, Default)]
pub struct MessageMetadata {
    /// Name of the data set.
    pub title: Option<String>,
    /// Edition of the data set.
    pub edition: Option<String>,
    /// Date of the data set, which is its publication date or, if it has
    /// none, its first date of another type.
    pub reference_date: Option<NaiveDate>,
    /// Organisation that provides the data set or, if none is given, its
    /// first point of contact.
    pub organisation: Option<Organisation>,
    /// Identifier of the metadata.
    pub file_identifier: Option<String>,
    /// Date the metadata was created, which may differ from the date of the
    /// data set.
    pub date_stamp: Option<NaiveDate>,
    /// Date on which the validity of the data set ends, or `None` if the
    /// end is unknown.
    pub expiration_date: Option<NaiveDate>,
}

/// Organisation behind a data set with the ways to contact it, e.g. to
/// report a data error (`CI_ResponsibleParty`).
#[derive(Clone, Eq, PartialEq, Debug, Default)]
pub struct Organisation {
    /// Name of the organisation.
    pub name: Option<String>,
    /// Phone numbers.
    pub phone: Vec<String>,
    /// Email addresses.
    pub email: Vec<String>,
    /// Postal address.
    pub address: Option<Address>,
    /// URL of the website.
    pub website: Option<String>,
}

/// Postal address of an [`Organisation`] (`CI_Address`).
#[derive(Clone, Eq, PartialEq, Debug, Default)]
pub struct Address {
    /// Address lines, e.g. street and house number.
    pub delivery_point: Vec<String>,
    /// City.
    pub city: Option<String>,
    /// State or province.
    pub administrative_area: Option<String>,
    /// Postal code.
    pub postal_code: Option<String>,
    /// Country.
    pub country: Option<String>,
}

/// Reads the `messageMetadata` up to its end tag and returns it with the
/// begin of its temporal extent (`gmd:EX_TemporalExtent`). An incomplete date
/// is added to `errors`.
pub(crate) fn read_message_metadata<R: BufRead>(
    stream: &mut Stream<R>,
    errors: &mut Vec<Error>,
) -> Result<(MessageMetadata, Option<DateTime<Utc>>), Error> {
    let mut buf = Vec::new();
    let mut metadata = MessageMetadata::default();
    let mut effective_time = None;
    // elements like the title occur at several places, so the full path
    // below messageMetadata identifies them
    let mut path = String::new();

    loop {
        buf.clear();
        match stream.read_event_into(&mut buf)? {
            Event::Start(element) => {
                let parent = path.len();
                path.push('/');
                path.push_str(element.local_name().as_ref());

                match path.as_str() {
                    "/MD_Metadata/fileIdentifier/CharacterString" => {
                        metadata.file_identifier = stream.read_optional_text(&element, owned)?
                    }
                    "/MD_Metadata/dateStamp/Date" | "/MD_Metadata/dateStamp/DateTime" => {
                        metadata.date_stamp = read_date(stream, &element, errors)?
                    }
                    "/MD_Metadata/identificationInfo/MD_DataIdentification/citation/CI_Citation/title/CharacterString" => {
                        metadata.title = stream.read_optional_text(&element, owned)?
                    }
                    "/MD_Metadata/identificationInfo/MD_DataIdentification/citation/CI_Citation/edition/CharacterString" => {
                        metadata.edition = stream.read_optional_text(&element, owned)?
                    }
                    "/MD_Metadata/identificationInfo/MD_DataIdentification/citation/CI_Citation/date/CI_Date" => {
                        let (date, is_publication) = read_cited_date(stream, errors)?;
                        if metadata.reference_date.is_none() || (is_publication && date.is_some()) {
                            metadata.reference_date = date;
                        }
                    }
                    "/MD_Metadata/identificationInfo/MD_DataIdentification/pointOfContact/CI_ResponsibleParty" => {
                        let (organisation, is_provider) = read_responsible_party(stream)?;
                        if metadata.organisation.is_none() || is_provider {
                            metadata.organisation = Some(organisation);
                        }
                    }
                    path if path.ends_with("/EX_TemporalExtent") => {
                        let extent = ValidTime::read(stream, "EX_TemporalExtent")?;
                        effective_time = Some(extent.begin());
                        metadata.expiration_date = extent.end().map(|end| end.date_naive());
                    }
                    // the element stays open and its children are read next
                    _ => continue,
                }

                path.truncate(parent);
            }
            Event::End(element) if element.local_name().as_ref() == "messageMetadata" => {
                return Ok((metadata, effective_time))
            }
            Event::End(_) => path.truncate(path.rfind('/').unwrap_or(0)),
            Event::Eof => {
                return Err(Error::InvalidXml(
                    "messageMetadata is not closed".to_string(),
                ))
            }
            _ => {}
        }
    }
}

/// Reads a `gmd:CI_Date` up to its end tag and returns its date and whether
/// it is the publication date.
fn read_cited_date<R: BufRead>(
    stream: &mut Stream<R>,
    errors: &mut Vec<Error>,
) -> Result<(Option<NaiveDate>, bool), Error> {
    let mut buf = Vec::new();
    let mut date = None;
    let mut is_publication = false;

    loop {
        buf.clear();
        match stream.read_event_into(&mut buf)? {
            Event::Start(element)
                if matches!(element.local_name().as_ref(), "Date" | "DateTime") =>
            {
                date = read_date(stream, &element, errors)?
            }
            // the attribute holds the code, the text is optional
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == "CI_DateTypeCode" =>
            {
                is_publication =
                    attribute(&element, "codeListValue")?.as_deref() == Some("publication")
            }
            Event::End(element) if element.local_name().as_ref() == "CI_Date" => {
                return Ok((date, is_publication))
            }
            Event::Eof => return Err(Error::InvalidXml("CI_Date is not closed".to_string())),
            _ => {}
        }
    }
}

/// Reads a `gmd:CI_ResponsibleParty` up to its end tag and returns its
/// organisation and whether it provides the data set.
fn read_responsible_party<R: BufRead>(
    stream: &mut Stream<R>,
) -> Result<(Organisation, bool), Error> {
    let mut buf = Vec::new();
    let mut organisation = Organisation::default();
    let mut address = Address::default();
    let mut is_provider = false;
    // the element opened last, which a text belongs to
    let mut property = String::new();

    loop {
        buf.clear();
        match stream.read_event_into(&mut buf)? {
            // the attribute holds the code, the text is optional
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == "CI_RoleCode" =>
            {
                is_provider =
                    attribute(&element, "codeListValue")?.as_deref() == Some("resourceProvider")
            }
            Event::Start(element)
                if matches!(element.local_name().as_ref(), "CharacterString" | "URL") =>
            {
                let text = stream.read_optional_text(&element, owned)?;
                match property.as_str() {
                    "organisationName" => organisation.name = text,
                    "voice" => organisation.phone.extend(text),
                    "electronicMailAddress" => organisation.email.extend(text),
                    "linkage" => organisation.website = text,
                    "deliveryPoint" => address.delivery_point.extend(text),
                    "city" => address.city = text,
                    "administrativeArea" => address.administrative_area = text,
                    "postalCode" => address.postal_code = text,
                    "country" => address.country = text,
                    _ => {}
                }
            }
            Event::Start(element) => {
                property.clear();
                property.push_str(element.local_name().as_ref());
            }
            Event::End(element) if element.local_name().as_ref() == "CI_ResponsibleParty" => {
                organisation.address = (address != Address::default()).then_some(address);
                return Ok((organisation, is_provider));
            }
            Event::Eof => {
                return Err(Error::InvalidXml(
                    "CI_ResponsibleParty is not closed".to_string(),
                ))
            }
            _ => {}
        }
    }
}

/// Reads the date of a `gco:Date` or `gco:DateTime` up to its end tag. An
/// incomplete date is added to `errors`.
fn read_date<R: BufRead>(
    stream: &mut Stream<R>,
    element: &BytesStart,
    errors: &mut Vec<Error>,
) -> Result<Option<NaiveDate>, Error> {
    match stream.read_optional_text(element, date) {
        Err(e @ Error::InvalidRecord(_)) => {
            errors.push(e);
            Ok(None)
        }
        result => result,
    }
}

/// Parses the date of a `gco:Date` or `gco:DateTime`.
fn date(text: &str) -> Result<NaiveDate, Error> {
    match NaiveDate::parse_and_remainder(text, "%Y-%m-%d") {
        // gco:Date may be a month with a time zone like 2026-09-02:00,
        // which is not the 2nd of September
        Ok((date, rest)) if !rest.starts_with(':') => Ok(date),
        _ => Err(Error::InvalidRecord(format!(
            "{text:?} is not a complete date"
        ))),
    }
}
