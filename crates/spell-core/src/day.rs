//! What "today" means.
//!
//! A day starts at a configurable local hour (`day_starts`, default 04:00, as in Anki),
//! so a session that runs past midnight still counts for the evening it started in.
//! Every "today", "this week", new-per-day limit and FSRS day count goes through a
//! [`Calendar`], so the rule lives in one place.
//!
//! Rows store the local day they happened on (`day` columns, 'YYYY-MM-DD') at
//! insert time, so travelling, a clock change or a new `day_starts` never moves past days.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

/// The default for the `day_starts` option.
pub const DEFAULT_DAY_STARTS: u8 = 4;

/// Where and when the day turns: the local time zone and the hour a new day starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    pub tz: TimeZone,
    /// 0 to 23. Checked by the `day_starts` option before it gets here.
    pub day_starts: u8,
}

impl Calendar {
    pub fn new(tz: TimeZone, day_starts: u8) -> Calendar {
        Calendar {
            tz,
            day_starts: day_starts.min(23),
        }
    }

    /// The day `ts` belongs to.
    pub fn day_of(&self, ts: Timestamp) -> Date {
        let local = ts.to_zoned(self.tz.clone()).datetime();
        // Wall-clock arithmetic: before `day_starts` belongs to the previous day.
        local
            .checked_sub(Span::new().hours(i64::from(self.day_starts)))
            .expect("clock within jiff's range")
            .date()
    }

    /// The instants at which `day` starts and ends (the start of the next day).
    ///
    /// A day around a clock change is 23 or 25 hours long.
    pub fn bounds(&self, day: Date) -> (Timestamp, Timestamp) {
        let start_of = |d: Date| {
            let hour = Time::new(self.day_starts as i8, 0, 0, 0).expect("an hour from 0 to 23");
            d.to_datetime(hour)
                .to_zoned(self.tz.clone())
                .expect("clock within jiff's range")
                .timestamp()
        };
        let next = day.tomorrow().expect("clock within jiff's range");
        (start_of(day), start_of(next))
    }
}

/// The value stored in `day` columns: 'YYYY-MM-DD'.
pub fn key(day: Date) -> String {
    day.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    /// UK time as a POSIX rule, so tests don't need a tz database
    /// (the Nix build sandbox has none).
    fn uk(day_starts: u8) -> Calendar {
        Calendar::new(
            TimeZone::posix("GMT0BST,M3.5.0/1,M10.5.0").unwrap(),
            day_starts,
        )
    }

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn the_day_turns_at_four_in_the_morning_by_default() {
        let cal = uk(DEFAULT_DAY_STARTS);
        // 03:59 and 04:00 BST (UTC+1) on 13 October.
        assert_eq!(cal.day_of(at("2026-10-13T02:59:00Z")), date(2026, 10, 12));
        assert_eq!(cal.day_of(at("2026-10-13T03:00:00Z")), date(2026, 10, 13));
        assert_eq!(cal.day_of(at("2026-10-13T22:30:00Z")), date(2026, 10, 13));
    }

    #[test]
    fn day_starts_moves_the_boundary() {
        let midnight = uk(0);
        assert_eq!(
            midnight.day_of(at("2026-10-12T23:30:00Z")),
            date(2026, 10, 13)
        );
        let (start, _) = midnight.bounds(date(2026, 10, 13));
        assert_eq!(start, at("2026-10-12T23:00:00Z"));
    }

    #[test]
    fn bounds_cover_the_day_from_four_to_four() {
        let (start, end) = uk(4).bounds(date(2026, 10, 13));
        assert_eq!(start, at("2026-10-13T03:00:00Z"));
        assert_eq!(end, at("2026-10-14T03:00:00Z"));
    }

    #[test]
    fn the_day_the_clocks_go_back_is_25_hours() {
        // UK clocks go back at 02:00 on 25 October 2026, inside the day of the 24th.
        let (start, end) = uk(4).bounds(date(2026, 10, 24));
        assert_eq!(end.as_second() - start.as_second(), 25 * 3600);
    }

    #[test]
    fn keys_sort_as_dates() {
        assert_eq!(key(date(2026, 1, 5)), "2026-01-05");
        assert!(key(date(2026, 1, 5)) < key(date(2026, 10, 1)));
    }
}
