//! A calendar's range and its all-day entries.

use chrono::NaiveDate;
use palantarr_sdk::{CalendarEntry, CalendarQuery};

#[test]
fn a_date_in_range_is_an_all_day_entry_and_one_outside_or_unreadable_is_none() {
    let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
    let december = CalendarQuery { start: day(1), end: day(31) };
    assert_eq!(december.day(" 2026-12-01 "), Some(day(1)));
    assert_eq!(december.day("2026-12-31"), Some(day(31)));
    assert_eq!(december.day("2027-01-01"), None);
    assert_eq!(december.day("soon"), None);

    let e = CalendarEntry::all_day(day(15));
    assert!(e.all_day);
    assert_eq!(e.at.to_rfc3339(), "2026-12-15T00:00:00+00:00");
}
