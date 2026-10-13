//! What "today" means.
//!
//! A day starts at 04:00 local time, as in Anki, so a session that runs past
//! midnight still counts for the evening it started in. Every "today", "this week",
//! new-per-day limit and FSRS day count goes through this module, so the rule lives
//! in one place.
//!
//! Rows store the local day they happened on (`day` columns, 'YYYY-MM-DD') at
//! insert time, so travelling or a clock change never moves past days.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

/// The local hour at which one day ends and the next begins.
pub const DAY_STARTS_AT_HOUR: i8 = 4;

/// The day `ts` belongs to, in `tz`.
pub fn day_of(ts: Timestamp, tz: &TimeZone) -> Date {
    let local = ts.to_zoned(tz.clone()).datetime();
    // Wall-clock arithmetic: 00:00 to 03:59 belongs to the previous day.
    local
        .checked_sub(Span::new().hours(i64::from(DAY_STARTS_AT_HOUR)))
        .expect("clock within jiff's range")
        .date()
}

/// The instants at which `day` starts and ends (the start of the next day).
///
/// A day around a clock change is 23 or 25 hours long.
pub fn bounds(day: Date, tz: &TimeZone) -> (Timestamp, Timestamp) {
    let start_of = |d: Date| {
        d.to_datetime(Time::constant(DAY_STARTS_AT_HOUR, 0, 0, 0))
            .to_zoned(tz.clone())
            .expect("clock within jiff's range")
            .timestamp()
    };
    let next = day.tomorrow().expect("clock within jiff's range");
    (start_of(day), start_of(next))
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
    fn uk() -> TimeZone {
        TimeZone::posix("GMT0BST,M3.5.0/1,M10.5.0").unwrap()
    }

    #[test]
    fn the_day_turns_at_four_in_the_morning() {
        let tz = uk();
        let at = |s: &str| s.parse::<Timestamp>().unwrap();
        // 03:59 and 04:00 BST (UTC+1) on 13 October.
        assert_eq!(day_of(at("2026-10-13T02:59:00Z"), &tz), date(2026, 10, 12));
        assert_eq!(day_of(at("2026-10-13T03:00:00Z"), &tz), date(2026, 10, 13));
        assert_eq!(day_of(at("2026-10-13T22:30:00Z"), &tz), date(2026, 10, 13));
    }

    #[test]
    fn bounds_cover_the_day_from_four_to_four() {
        let (start, end) = bounds(date(2026, 10, 13), &uk());
        assert_eq!(start, "2026-10-13T03:00:00Z".parse::<Timestamp>().unwrap());
        assert_eq!(end, "2026-10-14T03:00:00Z".parse::<Timestamp>().unwrap());
    }

    #[test]
    fn the_day_the_clocks_go_back_is_25_hours() {
        // UK clocks go back at 02:00 on 25 October 2026, inside the day of the 24th.
        let (start, end) = bounds(date(2026, 10, 24), &uk());
        assert_eq!(end.as_second() - start.as_second(), 25 * 3600);
    }

    #[test]
    fn keys_sort_as_dates() {
        assert_eq!(key(date(2026, 1, 5)), "2026-01-05");
        assert!(key(date(2026, 1, 5)) < key(date(2026, 10, 1)));
    }
}
