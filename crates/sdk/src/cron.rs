//! Minimal, zero-dependency 5-field UTC cron expression parser and matcher
//! (`minute hour day-of-month month day-of-week`).
//!
//! Supported syntax per field:
//! - `*` or `*/step`
//! - single values (`5`)
//! - ranges (`1-5`, `1-5/2`)
//! - comma-separated lists (`0,15,30,45`)
//! - Sunday as either `0` or `7` in the day-of-week field.
//!
//! Also supports standard shorthands: `@hourly`, `@daily`, `@weekly`, `@monthly`.

use chrono::{DateTime, Datelike, Timelike, Utc};

/// A parsed 5-field UTC cron schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CronSchedule {
    minutes: u64, // bits 0..=59
    hours: u32,   // bits 0..=23
    doms: u32,    // bits 1..=31
    months: u16,  // bits 1..=12
    dows: u8,     // bits 0..=6 (0 = Sunday)
    dom_any: bool,
    dow_any: bool,
}

impl CronSchedule {
    /// Parses a 5-field cron expression or `@hourly`/`@daily`/`@weekly`/`@monthly`.
    pub fn parse(expr: &str) -> Result<Self, String> {
        let expanded = match expr.trim() {
            "@hourly" => "0 * * * *",
            "@daily" => "0 0 * * *",
            "@weekly" => "0 0 * * 0",
            "@monthly" => "0 0 1 * *",
            other => other,
        };
        let fields: Vec<&str> = expanded.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!("expected 5 cron fields (minute hour dom month dow), got {}", fields.len()));
        }
        let minutes = parse_field(fields[0], 0, 59, false)?;
        let hours = parse_field(fields[1], 0, 23, false)? as u32;
        let dom_any = fields[2] == "*";
        let doms = parse_field(fields[2], 1, 31, false)? as u32;
        let months = parse_field(fields[3], 1, 12, false)? as u16;
        let dow_any = fields[4] == "*";
        let dows = parse_field(fields[4], 0, 7, true)? as u8;
        Ok(CronSchedule { minutes, hours, doms, months, dows, dom_any, dow_any })
    }

    /// Returns true if `dt` (evaluated in UTC at minute resolution) matches this schedule.
    pub fn matches(&self, dt: DateTime<Utc>) -> bool {
        let min = dt.minute();
        let hour = dt.hour();
        let dom = dt.day();
        let month = dt.month();
        let dow = dt.weekday().num_days_from_sunday();

        if (self.minutes & (1u64 << min)) == 0 {
            return false;
        }
        if (self.hours & (1u32 << hour)) == 0 {
            return false;
        }
        if (self.months & (1u16 << month)) == 0 {
            return false;
        }
        let dom_match = (self.doms & (1u32 << dom)) != 0;
        let dow_match = (self.dows & (1u8 << dow)) != 0;
        // Standard Vixie cron semantics: when both dom and dow are restricted
        // (neither is `*`), either matching triggers the job.
        if !self.dom_any && !self.dow_any { dom_match || dow_match } else { dom_match && dow_match }
    }
}

fn parse_field(field: &str, min: u32, max: u32, is_dow: bool) -> Result<u64, String> {
    if field.is_empty() {
        return Err("empty cron field".into());
    }
    let mut mask = 0u64;
    for part in field.split(',') {
        if part.is_empty() {
            return Err(format!("empty segment in cron field {field:?}"));
        }
        let (range_str, step) = match part.split_once('/') {
            Some((r, s)) => {
                let step: u32 = s.parse().map_err(|_| format!("invalid step {s:?} in {field:?}"))?;
                if step == 0 {
                    return Err(format!("step must be >= 1 in {field:?}"));
                }
                (r, step)
            }
            None => (part, 1),
        };
        let (start, end) = if range_str == "*" {
            (min, if is_dow { 6 } else { max })
        } else if let Some((a, b)) = range_str.split_once('-') {
            let a = parse_val(a, min, max)?;
            let b = parse_val(b, min, max)?;
            if a > b {
                return Err(format!("range start {a} exceeds end {b} in {field:?}"));
            }
            (a, b)
        } else {
            let v = parse_val(range_str, min, max)?;
            if part.contains('/') { (v, if is_dow { 6 } else { max }) } else { (v, v) }
        };
        let mut cur = start;
        while cur <= end {
            let bit = if is_dow && cur == 7 { 0 } else { cur };
            mask |= 1u64 << bit;
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    if mask == 0 {
        return Err(format!("cron field {field:?} matches nothing"));
    }
    Ok(mask)
}

fn parse_val(s: &str, min: u32, max: u32) -> Result<u32, String> {
    let v: u32 = s.parse().map_err(|_| format!("invalid cron value {s:?}"))?;
    if v < min || v > max {
        return Err(format!("cron value {v} out of range {min}..={max}"));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn parses_and_matches_standard_cron_expressions() {
        let s = CronSchedule::parse("*/15 2 * * 1-5").unwrap();
        // Monday 2026-11-23 02:30 UTC matches
        assert!(s.matches(Utc.with_ymd_and_hms(2026, 11, 23, 2, 30, 0).unwrap()));
        // Wrong minute
        assert!(!s.matches(Utc.with_ymd_and_hms(2026, 11, 23, 2, 31, 0).unwrap()));
        // Sunday (dow 0) doesn't match 1-5
        assert!(!s.matches(Utc.with_ymd_and_hms(2026, 11, 22, 2, 30, 0).unwrap()));

        // Sunday as 7
        let sun = CronSchedule::parse("0 4 * * 7").unwrap();
        assert!(sun.matches(Utc.with_ymd_and_hms(2026, 11, 22, 4, 0, 0).unwrap()));
        assert!(!sun.matches(Utc.with_ymd_and_hms(2026, 11, 23, 4, 0, 0).unwrap()));

        // Shorthands
        let daily = CronSchedule::parse("@daily").unwrap();
        assert!(daily.matches(Utc.with_ymd_and_hms(2026, 11, 22, 0, 0, 0).unwrap()));
        assert!(!daily.matches(Utc.with_ymd_and_hms(2026, 11, 22, 0, 1, 0).unwrap()));
    }

    #[test]
    fn rejects_invalid_cron_expressions() {
        for bad in ["", "* * *", "60 * * * *", "* 24 * * *", "* * 0 * *", "*/0 * * * *", "5-2 * * * *", "abc * * * *"] {
            assert!(CronSchedule::parse(bad).is_err(), "expected {bad:?} to fail");
        }
    }
}
