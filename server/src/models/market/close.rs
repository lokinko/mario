//! Completed daily bars only; exchange holidays are determined by actual source dates.
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Utc, Weekday};
use chrono_tz::Tz;
/// Canonical Yahoo symbols used by the portfolio. The delay lets the daily bar settle.
fn session(symbol: &str) -> Option<(Tz, NaiveTime)> {
    let (zone, hour, minute) = if symbol.ends_with(".SS") || symbol.ends_with(".SZ") {
        (chrono_tz::Asia::Shanghai, 15, 5)
    } else if symbol.ends_with(".HK") {
        (chrono_tz::Asia::Hong_Kong, 16, 15)
    } else if !symbol.is_empty() && symbol.bytes().all(|b| b.is_ascii_uppercase() || b == b'-') {
        (chrono_tz::America::New_York, 16, 15)
    } else {
        return None;
    };
    Some((zone, NaiveTime::from_hms_opt(hour, minute, 0).unwrap()))
}
pub(crate) fn completed_day(
    canonical_symbol: &str,
    requested: NaiveDate,
    now: DateTime<Utc>,
) -> NaiveDate {
    let Some((zone, close)) = session(canonical_symbol) else {
        return requested.min(now.date_naive() - chrono::Duration::days(1));
    };
    let local = now.with_timezone(&zone);
    let latest = if local.time() >= close {
        local.date_naive()
    } else {
        local.date_naive() - chrono::Duration::days(1)
    };
    let mut day = requested.min(latest);
    while matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
        day -= chrono::Duration::days(1);
    }
    day
}
/// A known exchange must not interpret its timestamps using another market's time zone.
pub(crate) fn matches_timezone(canonical_symbol: &str, zone: Tz) -> bool {
    session(canonical_symbol).is_none_or(|(expected, _)| expected == zone)
}
