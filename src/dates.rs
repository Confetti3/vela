//! Dates from the export, and how they are shown.

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};

pub const DAY: i64 = 86_400;

/// Export dates look like `Aug 13, 2026`.
pub fn parse_export(text: &str) -> Option<i64> {
    let date = NaiveDate::parse_from_str(text.trim(), "%b %d, %Y").ok()?;
    Some(date.and_hms_opt(12, 0, 0)?.and_utc().timestamp())
}

/// `Aug 13, 2026`, `2026-08-13`, or either with a time after it.
pub fn parse_any(text: &str) -> Option<i64> {
    if let Ok(time) = DateTime::parse_from_rfc3339(text.trim()) {
        return Some(time.timestamp());
    }
    parse_export(text).or_else(|| {
        let date = NaiveDate::parse_from_str(text.trim().get(..10)?, "%Y-%m-%d").ok()?;
        Some(date.and_hms_opt(12, 0, 0)?.and_utc().timestamp())
    })
}

/// `2026-08-13`, for files.
pub fn iso(at: i64) -> String {
    local(at).map_or_else(String::new, |time| time.format("%Y-%m-%d").to_string())
}

pub fn now() -> i64 {
    Local::now().timestamp()
}

fn local(at: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(at, 0).single()
}

/// Local calendar day number, for grouping plays by day.
pub fn day(at: i64) -> i64 {
    let offset = local(at).map_or(0, |time| i64::from(time.offset().local_minus_utc()));
    (at + offset).div_euclid(DAY)
}

pub fn hour(at: i64) -> u32 {
    local(at).map_or(0, |time| time.hour())
}

/// Month of a moment, 1 to 12.
pub fn month(at: i64) -> u32 {
    local(at).map_or(1, |time| time.month())
}

/// The moment the scenery is drawn for. `VELA_NOW=2026-10-31T21:30` pretends it
/// is another one, to look at the seasons.
fn shown() -> DateTime<Local> {
    std::env::var("VELA_NOW")
        .ok()
        .and_then(|text| NaiveDateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M").ok())
        .and_then(|time| Local.from_local_datetime(&time).earliest())
        .unwrap_or_else(Local::now)
}

pub fn month_day() -> (u32, u32) {
    let now = shown();
    (now.month(), now.day())
}

/// Time of day right now, in hours with a fraction.
pub fn clock() -> f32 {
    let now = shown();
    now.hour() as f32 + now.minute() as f32 / 60.0
}

/// Weekday of a moment, Monday first.
pub fn weekday(at: i64) -> usize {
    local(at).map_or(0, |time| time.weekday().num_days_from_monday() as usize)
}

/// "Monday 22 December", for the masthead of Home.
pub fn today() -> String {
    shown().format("%A %-d %B").to_string()
}

/// "today", "3 days ago", then the date itself after a month.
pub fn relative(at: i64, now: i64) -> String {
    let plural = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match day(now) - day(at) {
        i64::MIN..=0 => match (now - at).max(0) / 60 {
            0 => "just now".into(),
            minutes @ 1..60 => plural(minutes, "minute"),
            _ => "today".into(),
        },
        1 => "yesterday".into(),
        days @ 2..7 => plural(days, "day"),
        days @ 7..31 => plural(days / 7, "week"),
        _ => local(at).map_or_else(String::new, |time| time.format("%b %-d, %Y").to_string()),
    }
}

pub fn greeting() -> &'static str {
    match shown().hour() {
        5..12 => "Good morning",
        12..18 => "Good afternoon",
        18..23 => "Good evening",
        _ => "Still up?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_dates_parse_and_other_fields_do_not() {
        let at = parse_export("Aug 13, 2026").unwrap();
        assert_eq!(at.div_euclid(DAY), 20_678);
        for text in ["Confelgi", "3:03", "", "Smarch 1, 2026"] {
            assert_eq!(parse_export(text), None);
        }
    }

    #[test]
    fn relative_dates_step_through_units() {
        let now = parse_export("Aug 13, 2026").unwrap();
        assert_eq!(relative(now, now), "just now");
        assert_eq!(relative(now - 60, now), "1 minute ago");
        assert_eq!(relative(now - DAY, now), "yesterday");
        assert_eq!(relative(now - 3 * DAY, now), "3 days ago");
        assert_eq!(relative(now - 15 * DAY, now), "2 weeks ago");
        assert!(relative(now - 200 * DAY, now).contains("2026"));
    }
}
