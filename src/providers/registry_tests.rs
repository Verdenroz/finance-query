//! Tests that need the full provider registry.

use super::*;
use crate::error::FinanceError;

// Holds because `initialize` builds the keyed client, joining the shared bucket
// during `build`.
#[cfg(feature = "fmp")]
#[tokio::test]
async fn the_latest_built_budget_wins_whichever_instance_calls_first() {
    async fn build(rpm: u32) -> crate::Providers {
        crate::Providers::builder()
            .providers([Provider::Fmp])
            .api_key(Provider::Fmp, "budget-at-build")
            .requests_per_minute(Provider::Fmp, rpm)
            .route(Capability::CHART, [Provider::Fmp])
            .build()
            .await
            .unwrap()
    }
    async fn bucket(
        providers: &crate::Providers,
    ) -> std::sync::Arc<finance_query_base::support::rate_limiter::RateLimiter> {
        providers
            .set
            .fetch(Capability::CHART, |_| async {
                Ok(finance_query_base::support::keys::scoped_key("fmp")
                    .unwrap()
                    .limiter("fmp", 0.1))
            })
            .await
            .unwrap()
    }

    let fast = build(6000).await;
    let slow = build(60).await;
    let limiter = bucket(&slow).await;
    assert!(std::sync::Arc::ptr_eq(&limiter, &bucket(&fast).await));
    limiter.acquire().await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(200), limiter.acquire())
            .await
            .is_err()
    );
}

fn adapter_capabilities(provider: Provider) -> Capability {
    match provider {
        Provider::Yahoo => ProviderAdapter::capabilities(
            &finance_query_yahoo::providers::yahoo::YahooProvider::unauthenticated(),
        ),
        #[cfg(feature = "massive")]
        Provider::Massive => ProviderAdapter::capabilities(
            &finance_query_massive::providers::massive::MassiveProvider,
        ),
        #[cfg(feature = "fmp")]
        Provider::Fmp => {
            ProviderAdapter::capabilities(&finance_query_fmp::providers::fmp::FmpProvider)
        }
        #[cfg(feature = "alphavantage")]
        Provider::AlphaVantage => ProviderAdapter::capabilities(
            &finance_query_alphavantage::providers::alphavantage::AlphaVantageProvider,
        ),
        #[cfg(feature = "coingecko")]
        Provider::CoinGecko => ProviderAdapter::capabilities(
            &finance_query_coingecko::providers::coingecko::CoinGeckoProvider,
        ),
        #[cfg(feature = "fred")]
        Provider::Fred => {
            ProviderAdapter::capabilities(&finance_query_fred::providers::fred::FredProvider)
        }
        #[cfg(feature = "worldbank")]
        Provider::WorldBank => ProviderAdapter::capabilities(
            &finance_query_worldbank::providers::worldbank::WorldBankProvider,
        ),
        #[cfg(feature = "fiscaldata")]
        Provider::FiscalData => ProviderAdapter::capabilities(
            &finance_query_fiscaldata::providers::fiscaldata::FiscalDataProvider,
        ),
        #[cfg(feature = "bls")]
        Provider::Bls => {
            ProviderAdapter::capabilities(&finance_query_bls::providers::bls::BlsProvider)
        }
        #[cfg(feature = "frankfurter")]
        Provider::Frankfurter => ProviderAdapter::capabilities(
            &finance_query_frankfurter::providers::frankfurter::FrankfurterProvider,
        ),
        #[cfg(feature = "binance")]
        Provider::Binance => ProviderAdapter::capabilities(
            &finance_query_binance::providers::binance::BinanceProvider,
        ),
        #[cfg(feature = "kraken")]
        Provider::Kraken => {
            ProviderAdapter::capabilities(&finance_query_kraken::providers::kraken::KrakenProvider)
        }
        #[cfg(feature = "finra")]
        Provider::Finra => {
            ProviderAdapter::capabilities(&finance_query_finra::providers::finra::FinraProvider)
        }
        #[cfg(feature = "defillama")]
        Provider::DefiLlama => ProviderAdapter::capabilities(
            &finance_query_defillama::providers::defillama::DefiLlamaProvider,
        ),
        #[cfg(feature = "gdelt")]
        Provider::Gdelt => {
            ProviderAdapter::capabilities(&finance_query_gdelt::providers::gdelt::GdeltProvider)
        }
        #[cfg(feature = "cftc")]
        Provider::Cftc => {
            ProviderAdapter::capabilities(&finance_query_cftc::providers::cftc::CftcProvider)
        }
        #[cfg(feature = "nasdaq")]
        Provider::Nasdaq => {
            ProviderAdapter::capabilities(&finance_query_nasdaq::providers::nasdaq::NasdaqProvider)
        }
        #[cfg(feature = "wikipedia")]
        Provider::Wikipedia => ProviderAdapter::capabilities(
            &finance_query_wikipedia::providers::wikipedia::WikipediaProvider,
        ),
        #[cfg(any(feature = "housetrades", feature = "senatetrades"))]
        Provider::CongressTrades => ProviderAdapter::capabilities(
            &finance_query_congress::providers::congresstrades::CongressTradesProvider,
        ),
        Provider::Edgar => {
            ProviderAdapter::capabilities(&finance_query_edgar::providers::edgar::EdgarProvider)
        }
        Provider::LocalMarketCalendar => {
            ProviderAdapter::capabilities(&market_calendar::LocalMarketCalendarProvider)
        }
        Provider::LocalExchange => {
            ProviderAdapter::capabilities(&local_exchanges::LocalExchangeProvider)
        }
        Provider::Custom(_) => Capability::NONE,
        other => unreachable!("unmapped provider {other}"),
    }
}

#[test]
fn provider_capability_table_matches_adapters() {
    for provider in Provider::all() {
        assert_eq!(
            provider.capabilities(),
            adapter_capabilities(provider),
            "{provider} table drifted from its adapter accessors"
        );
    }
}

#[cfg(feature = "fred")]
#[tokio::test]
async fn builds_without_a_fred_key() {
    let providers = crate::Providers::builder().build().await;

    assert!(providers.is_ok());
}

/// Alpha Vantage advertises FILINGS for insider trades only, so a
/// capability-based check would drop EDGAR and break `filings()`.
#[test]
#[cfg(feature = "alphavantage")]
fn a_filings_advertising_provider_does_not_suppress_edgar() {
    assert!(
        ProviderAdapter::capabilities(
            &finance_query_alphavantage::providers::alphavantage::AlphaVantageProvider
        )
        .contains(Capability::FILINGS)
    );
    assert!(build::needs_edgar_injection(&[Provider::AlphaVantage]));
}

#[tokio::test]
async fn an_empty_api_key_is_rejected_at_build() {
    let err = crate::Providers::builder()
        .api_key(Provider::Yahoo, "   ")
        .build()
        .await
        .expect_err("an empty key is refused");
    assert!(matches!(err, FinanceError::InvalidParameter { .. }));
}

#[tokio::test]
async fn a_retry_policy_of_zero_attempts_is_rejected_at_build() {
    let err = crate::Providers::builder()
        .retry(crate::RetryPolicy::new(0))
        .build()
        .await
        .expect_err("zero attempts is refused");
    assert!(matches!(err, FinanceError::InvalidParameter { .. }));
}

#[test]
fn debug_names_keyed_providers_without_their_keys() {
    let builder = crate::Providers::builder().api_key(Provider::Yahoo, "super-secret");
    let rendered = format!("{builder:?}");
    assert!(rendered.contains("yahoo"));
    assert!(!rendered.contains("super-secret"));
}

#[tokio::test]
async fn unrouted_holidays_fall_back_to_the_local_calendar() {
    let providers = crate::Providers::builder().build().await.unwrap();

    let holidays = providers.calendar().holidays().await.unwrap();

    assert!(!holidays.is_empty());
    assert!(
        holidays
            .iter()
            .all(|entry| matches!(entry.detail, crate::CalendarDetail::MarketHoliday { .. }))
    );
}

#[tokio::test]
async fn a_calendar_route_does_not_reach_the_local_calendar() {
    let providers = crate::Providers::builder()
        .route(Capability::CALENDAR, [Provider::Yahoo])
        .build()
        .await
        .unwrap();

    let err = providers.calendar().holidays().await.unwrap_err();

    assert!(matches!(err, FinanceError::NotSupported { .. }), "{err:?}");
}

#[tokio::test]
async fn a_selection_without_yahoo_gets_no_calendar_fallback() {
    let providers = crate::Providers::builder()
        .providers([Provider::Edgar])
        .build()
        .await
        .unwrap();
    let calendar = providers.calendar();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();

    let holidays = calendar.holidays().await.unwrap_err();
    let earnings = calendar.earnings(day, day).await.unwrap_err();

    assert!(
        matches!(holidays, FinanceError::NoProviderAvailable { .. }),
        "{holidays:?}"
    );
    assert!(
        matches!(earnings, FinanceError::NoProviderAvailable { .. }),
        "{earnings:?}"
    );
}

#[tokio::test]
async fn health_reports_the_local_calendar_after_it_serves_holidays() {
    let providers = crate::Providers::builder().build().await.unwrap();

    providers.calendar().holidays().await.unwrap();

    let local = providers
        .health()
        .into_iter()
        .find(|h| h.provider == Provider::LocalMarketCalendar)
        .expect("local calendar is in the set");
    assert_eq!(local.recent_successes, 1);
}

#[tokio::test]
async fn a_combined_route_applies_to_each_capability_in_it() {
    let providers = crate::Providers::builder()
        .route(Capability::QUOTE | Capability::CHART, [Provider::Edgar])
        .build()
        .await
        .unwrap();

    for cap in [Capability::QUOTE, Capability::CHART] {
        let served_by = providers.set.fetch(cap, |p| {
            let id = p.id();
            async move { Ok(id) }
        });
        assert_eq!(served_by.await.unwrap(), Provider::Edgar, "{cap}");
    }
}

#[tokio::test]
async fn a_route_with_no_capability_is_rejected_at_build() {
    for builder in [
        crate::Providers::builder().route(Capability::NONE, [Provider::Edgar]),
        crate::Providers::builder().route_with(
            Capability::NONE,
            [Provider::Edgar],
            Fetch::Parallel,
        ),
    ] {
        let err = builder
            .build()
            .await
            .expect_err("an empty route is refused");
        assert!(
            matches!(err, FinanceError::InvalidParameter { .. }),
            "{err:?}"
        );
    }
}
