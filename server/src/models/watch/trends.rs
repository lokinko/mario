//! Chart facts only. No observation thresholds, account state or trading actions.
use chrono::{Datelike, NaiveDate};
use std::collections::BTreeMap;
/// Chart projection is independent of the longer public storage window.
pub const WINDOW_YEARS: u32 = 5;
dto! { #[derive(PartialEq)] pub struct TrendPoint { pub day: NaiveDate, pub close: Option<f64>, pub weekly_lower: Option<f64>, pub weekly_middle: Option<f64>, pub weekly_upper: Option<f64>, pub monthly_middle: Option<f64>, pub ma20: Option<f64>, pub ma60: Option<f64>, pub golden_cross: bool, pub provisional: bool } }
st! { #[derive(Default)] struct Period { last: Option<f64>, missing: bool } }
impl Period {
    fn push(&mut self, value: Option<f64>) {
        self.last = value.filter(|v| v.is_finite() && *v > 0.0);
        self.missing |= self.last.is_none();
    }
    fn close(&self) -> Option<f64> {
        self.last.filter(|_| !self.missing)
    }
}
fn average(values: &[Option<f64>], length: usize) -> Option<f64> {
    let window = values.get(values.len().checked_sub(length)?..)?;
    let mean = window.iter().copied().sum::<Option<f64>>()? / length as f64;
    mean.is_finite().then_some(mean)
}
/// Input prices already share the observation's adjusted, current-price unit.
/// Monthly values are frozen at each weekly endpoint, including that partial
/// month; a later monthly close must never be copied into earlier weeks.
pub fn calculate(sessions: &[(NaiveDate, Option<f64>)]) -> Vec<TrendPoint> {
    let mut sessions: BTreeMap<_, _> = sessions.iter().copied().collect();
    if let Some((&end, _)) = sessions.last_key_value() {
        let start = end
            .checked_sub_months(chrono::Months::new(WINDOW_YEARS * 12))
            .unwrap();
        sessions.retain(|day, _| *day >= start);
    }
    let mut weeks = BTreeMap::<_, Period>::new();
    let mut months = BTreeMap::<_, Period>::new();
    let mut points = Vec::new();
    let mut previous = None;
    let mut dates = sessions.iter().peekable();
    while let Some((&day, &value)) = dates.next() {
        let week = day.iso_week();
        let week_key = (week.year(), week.week());
        weeks.entry(week_key).or_default().push(value);
        months
            .entry((day.year(), day.month()))
            .or_default()
            .push(value);
        if dates
            .peek()
            .is_some_and(|(next, _)| next.iso_week() == week)
        {
            continue;
        }
        let weekly: Vec<_> = weeks
            .values()
            .enumerate()
            .map(|(i, p)| (i > 0).then(|| p.close()).flatten())
            .collect();
        let monthly: Vec<_> = months
            .values()
            .enumerate()
            .map(|(i, p)| (i > 0).then(|| p.close()).flatten())
            .collect();
        let close = weeks[&week_key].last;
        let bands = super::band(&weekly, close.unwrap_or(1.0));
        let ma20 = average(&weekly, 20);
        let ma60 = average(&weekly, 60);
        let pair = ma20.zip(ma60);
        let golden_cross = previous
            .zip(pair)
            .is_some_and(|((a, b), (c, d))| a <= b && c > d);
        previous = pair;
        points.push(TrendPoint {
            day,
            close,
            weekly_lower: bands.as_ref().map(|b| b.lower),
            weekly_middle: bands.as_ref().map(|b| b.middle),
            weekly_upper: bands.as_ref().map(|b| b.upper),
            monthly_middle: average(&monthly, 20),
            ma20,
            ma60,
            golden_cross,
            provisional: dates.peek().is_none() && day.weekday().num_days_from_monday() < 4,
        });
    }
    points
}
