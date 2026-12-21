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

use std::fmt;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use time::OffsetDateTime;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

// AIRAC 1901: January 3, 2019
// This is a known AIRAC effective date (Thursday)
const REFERENCE_DATE: NaiveDate =
    NaiveDate::from_ymd_opt(2019, 1, 3).expect("2019-01-03 should be a valid date");

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum CycleValidity {
    Valid,
    Expired,
    Future,
}

impl fmt::Display for CycleValidity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Valid => write!(f, "valid"),
            Self::Expired => write!(f, "expired"),
            Self::Future => write!(f, "future"),
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct AiracCycle {
    year: u8,
    cycle: u8,
}

impl AiracCycle {
    pub fn new(year: u8, cycle: u8) -> Self {
        Self { year, cycle }
    }

    pub fn year(&self) -> u8 {
        self.year
    }

    pub fn cycle(&self) -> u8 {
        self.cycle
    }

    /// Calculates the effective date when this AIRAC cycle starts.
    ///
    /// The cycle's two-digit year is read in the century that puts it
    /// closest to today's UTC date.
    ///
    /// Returns `None` if the calculated date is either to far in the future or
    /// past.
    pub fn effective_date(&self) -> Option<NaiveDate> {
        self.effective_date_near(today())
    }

    fn effective_date_near(&self, today: NaiveDate) -> Option<NaiveDate> {
        // now we need to get the first Thursday of the year
        let year = self.year_near(today.year());
        let first_thu = NaiveDate::from_weekday_of_month_opt(year, 1, Weekday::Thu, 1)
            .expect("the year should be before before 262143 CE");

        // align with the 28-day AIRAC cycle pattern
        let days_since_ref = (first_thu - REFERENCE_DATE).num_days();
        let cycle_offset = days_since_ref.rem_euclid(28);

        let first_airac_of_year = if cycle_offset == 0 {
            first_thu
        } else {
            first_thu + Duration::days(28 - cycle_offset)
        };

        // calculate the target cycle date
        let target_date = first_airac_of_year + Duration::days(28 * (self.cycle - 1) as i64);

        // verify the date makes sense (not too far into the future/past)
        if target_date.year() == year || (self.cycle == 1 && target_date.year() == year - 1) {
            Some(target_date)
        } else {
            None
        }
    }

    /// The full year ending in the cycle's two digits that lies within
    /// 50 years before and 49 years after `year`.
    fn year_near(&self, year: i32) -> i32 {
        let candidate = year - year.rem_euclid(100) + self.year as i32;

        if candidate - year > 49 {
            candidate - 100
        } else if year - candidate > 50 {
            candidate + 100
        } else {
            candidate
        }
    }

    /// Calculates the end date when this AIRAC cycle expires
    ///
    /// Returns `None` if the effective date is invalid.
    pub fn end_date(&self) -> Option<NaiveDate> {
        self.effective_date()
            .map(|start| start + Duration::days(27)) // 28-day cycle (0-27 days)
    }

    /// Checks if the cycle is valid for the date.
    ///
    /// Returns `None` if the effective date is invalid.
    pub fn valid_for_date(&self, date: NaiveDate) -> Option<CycleValidity> {
        let start_date = self.effective_date()?;
        let end_date = self.end_date()?;

        if date < start_date {
            Some(CycleValidity::Future)
        } else if date > end_date {
            Some(CycleValidity::Expired)
        } else {
            Some(CycleValidity::Valid)
        }
    }

    /// Checks if the cycle is now valid with reference to the UTC date.
    ///
    /// Returns `None` if the effective date is invalid.
    pub fn now_valid(&self) -> Option<CycleValidity> {
        self.valid_for_date(today())
    }
}

fn today() -> NaiveDate {
    let now = OffsetDateTime::now_utc().date();
    let y = now.year();
    let m: u8 = now.month().into();
    let d = now.day();

    NaiveDate::from_ymd_opt(y, m as u32, d as u32).expect("now should be a valid date")
}

impl fmt::Display for AiracCycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}{:02}", self.year, self.cycle)
    }
}

/// Converts a date into the AIRAC cycle that is effective on that date.
///
/// The cycle's year holds the last two digits of the year, as the YYCC
/// identifier does.
impl From<NaiveDate> for AiracCycle {
    fn from(date: NaiveDate) -> Self {
        let cycles_since_ref = (date - REFERENCE_DATE).num_days().div_euclid(28);
        let effective_date = REFERENCE_DATE + Duration::days(cycles_since_ref * 28);

        // the first cycle of a year starts within the first 28 days
        let cycle = effective_date.ordinal0() / 28 + 1;
        let year = effective_date.year().rem_euclid(100) as u8;

        Self::new(year, cycle as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_effective_dates() {
        // TODO: Add more known cycles.
        let cycle = AiracCycle::new(25, 9);
        assert_eq!(cycle.effective_date(), NaiveDate::from_ymd_opt(2025, 09, 4));
        assert_eq!(cycle.end_date(), NaiveDate::from_ymd_opt(2025, 10, 1));

        let cycle = AiracCycle::new(15, 1);
        assert_eq!(cycle.effective_date(), NaiveDate::from_ymd_opt(2015, 1, 8));
    }

    #[test]
    fn reads_year_in_century_closest_to_today() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("date should be valid");
        let year_near = |cycle: AiracCycle, today| {
            cycle
                .effective_date_near(today)
                .map(|effective_date| effective_date.year())
        };

        assert_eq!(
            AiracCycle::new(25, 9).effective_date_near(date(2026, 11, 12)),
            Some(date(2025, 9, 4))
        );
        assert_eq!(
            year_near(AiracCycle::new(0, 1), date(2099, 12, 1)),
            Some(2100)
        );
        assert_eq!(
            year_near(AiracCycle::new(99, 13), date(2100, 1, 15)),
            Some(2099)
        );
    }

    #[test]
    fn test_cycle_validity() {
        // AIRAC 2509 goes from 2025-09-04 till 2025-10-01
        let cycle = AiracCycle::new(25, 9);

        let mid_date =
            NaiveDate::from_ymd_opt(2025, 9, 18).expect("2025-09-08 should be a valid date");
        assert_eq!(cycle.valid_for_date(mid_date), Some(CycleValidity::Valid));

        let outdated_date =
            NaiveDate::from_ymd_opt(2025, 10, 18).expect("2025-10-08 should be a valid date");
        assert_eq!(
            cycle.valid_for_date(outdated_date),
            Some(CycleValidity::Expired)
        );
    }

    #[test]
    fn derives_cycle_from_date() {
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("date should be valid");

        assert_eq!(AiracCycle::from(date(2025, 9, 3)), AiracCycle::new(25, 8));
        assert_eq!(AiracCycle::from(date(2025, 9, 4)), AiracCycle::new(25, 9));
        assert_eq!(
            AiracCycle::from(date(2026, 10, 29)),
            AiracCycle::new(26, 11)
        );
        assert_eq!(
            AiracCycle::from(date(2026, 11, 25)),
            AiracCycle::new(26, 11)
        );
        assert_eq!(
            AiracCycle::from(date(2026, 11, 26)),
            AiracCycle::new(26, 12)
        );
        assert_eq!(AiracCycle::from(date(2026, 1, 1)), AiracCycle::new(25, 13));
        assert_eq!(
            AiracCycle::from(date(2020, 12, 31)),
            AiracCycle::new(20, 14)
        );
        assert_eq!(AiracCycle::from(date(1999, 12, 31)).year(), 99);
        assert_eq!(AiracCycle::from(date(2100, 6, 15)).year(), 0);
    }

    #[test]
    fn test_identifier_format() {
        let cycle = AiracCycle::new(25, 9);
        assert_eq!(cycle.to_string(), "2509");
    }
}
