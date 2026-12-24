use std::sync::Arc;

use chrono::{Days, NaiveDate, Utc};

use crate::cache::{self, Cache};
use finance_query::{CalendarKind, Providers};

use super::{ServiceError, ServiceResult};

const DEFAULT_WINDOW_DAYS: u64 = 6;

/// An omitted `from` becomes `today`; an omitted `to` becomes six days after `from`.
fn window(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    today: NaiveDate,
) -> (NaiveDate, NaiveDate) {
    let from = from.unwrap_or(today);
    let to = to.unwrap_or_else(|| {
        from.checked_add_days(Days::new(DEFAULT_WINDOW_DAYS))
            .unwrap_or(NaiveDate::MAX)
    });
    (from, to)
}

/// Market-wide event calendar of `kind` over `[from, to]`, via
/// `Capability::CALENDAR` (Yahoo market status; the always-on local holiday
/// calendar; Nasdaq earnings/IPO/dividend/split; FRED economic releases when
/// configured).
pub async fn get_market_calendar(
    cache: &Cache,
    providers: &Arc<Providers>,
    kind: CalendarKind,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> ServiceResult {
    let (from, to) = window(from, to, Utc::now().date_naive());
    let cache_key = Cache::key(
        "market-calendar",
        &[&format!("{kind:?}"), &from.to_string(), &to.to_string()],
    );
    let providers = Arc::clone(providers);

    cache
        .get_or_fetch(
            &cache_key,
            cache::ttl::HISTORICAL,
            cache::is_market_open(),
            || async move {
                let entries = providers.calendar().fetch(kind, from, to).await?;
                serde_json::to_value(&entries).map_err(|e| Box::new(e) as ServiceError)
            },
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 15).unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn omitted_dates_default_to_the_week_ahead() {
        assert_eq!(
            window(None, None, today()),
            (date(2026, 11, 15), date(2026, 11, 21))
        );
    }

    #[test]
    fn omitted_to_follows_the_given_from() {
        assert_eq!(
            window(Some(date(2026, 12, 30)), None, today()),
            (date(2026, 12, 30), date(2027, 1, 5))
        );
    }

    #[test]
    fn a_from_at_the_last_date_ends_the_window_there() {
        assert_eq!(
            window(Some(NaiveDate::MAX), None, today()),
            (NaiveDate::MAX, NaiveDate::MAX)
        );
    }

    #[test]
    fn given_dates_pass_through_unchanged() {
        assert_eq!(
            window(Some(date(2026, 1, 1)), Some(date(2026, 1, 31)), today()),
            (date(2026, 1, 1), date(2026, 1, 31))
        );
    }
}
