use chrono::NaiveDate;
use std::sync::Arc;

use super::*;
use crate::domains::{CryptoCoin, EconomicCatalog, FuturesContract, Market};
use crate::error::Result;
use crate::init;
use crate::models::chart::events::ChartEvents;
use crate::models::corporate::news::News;
use crate::models::crypto::defi::{ProtocolTvl, TvlPoint};
use crate::models::crypto::{CryptoQuote, GlobalCryptoStats, TrendingCoin};
use crate::models::economic::{
    EconomicSeries, MacroObservation, ReleaseDate, TreasuryAuction, TreasuryAuctionQuery,
    UpcomingAuction,
};
use crate::models::futures::FuturesQuote;
use crate::models::futures::cot::CommitmentsOfTraders;
use crate::models::sentiment::{SentimentLabel, SymbolSentiment};

struct Acme;

impl ProviderCore for Acme {
    fn id(&self) -> Provider {
        Provider::custom("acme")
    }
}

#[async_trait::async_trait]
impl CorporateProvider for Acme {
    async fn fetch_news(&self, _: &str) -> Result<Vec<News>> {
        Ok(Vec::new())
    }

    async fn fetch_events(&self, _: &str) -> Result<ChartEvents> {
        Ok(ChartEvents::default())
    }

    async fn fetch_symbol_sentiment(&self, symbol: &str) -> Result<SymbolSentiment> {
        Ok(init!(SymbolSentiment {
            score: Some(0.5),
            label: (symbol == "AAPL").then_some(SentimentLabel::Bullish),
        }))
    }
}

#[async_trait::async_trait]
impl CryptoProvider for Acme {
    async fn fetch_crypto_quote(&self, _: &str, _: &str) -> Result<CryptoQuote> {
        Ok(CryptoQuote::default())
    }

    async fn fetch_protocol_tvl(&self, protocol: &str) -> Result<ProtocolTvl> {
        Ok(init!(ProtocolTvl {
            slug: protocol.to_string(),
            ..Default::default()
        }))
    }

    async fn fetch_protocol_tvl_history(&self, _: &str) -> Result<Vec<TvlPoint>> {
        Ok(vec![init!(TvlPoint {
            timestamp: 1,
            tvl: 2.0,
        })])
    }

    async fn fetch_crypto_trending(&self) -> Result<Vec<TrendingCoin>> {
        Ok(vec![init!(TrendingCoin {
            id: Some("acme-coin".to_string()),
            ..Default::default()
        })])
    }

    async fn fetch_crypto_global(&self) -> Result<GlobalCryptoStats> {
        Ok(init!(GlobalCryptoStats {
            markets: Some(7),
            ..Default::default()
        }))
    }
}

#[async_trait::async_trait]
impl EconomicProvider for Acme {
    async fn fetch_economic_series(&self, _: &str) -> Result<EconomicSeries> {
        Ok(EconomicSeries::default())
    }

    async fn fetch_economic_release_dates(&self) -> Result<Vec<ReleaseDate>> {
        Ok(vec![init!(ReleaseDate {
            release_id: 10,
            release_name: "Acme Index".to_string(),
            date: NaiveDate::from_ymd_opt(2099, 1, 1).unwrap(),
        })])
    }

    async fn fetch_economic_latest_observation(&self, _: &str) -> Result<Option<MacroObservation>> {
        Ok(Some(init!(MacroObservation {
            date: NaiveDate::from_ymd_opt(2099, 1, 1).unwrap(),
            value: Some(3.0),
        })))
    }

    async fn fetch_treasury_auctions(
        &self,
        _: &TreasuryAuctionQuery,
    ) -> Result<Vec<TreasuryAuction>> {
        Ok(vec![init!(TreasuryAuction {
            cusip: "acme-cusip".to_string(),
            ..Default::default()
        })])
    }

    async fn fetch_upcoming_auctions(&self) -> Result<Vec<UpcomingAuction>> {
        Ok(vec![init!(UpcomingAuction {
            cusip: "acme-upcoming".to_string(),
            ..Default::default()
        })])
    }
}

#[async_trait::async_trait]
impl FuturesProvider for Acme {
    async fn fetch_futures_quote(&self, _: &str) -> Result<FuturesQuote> {
        Ok(FuturesQuote::default())
    }

    async fn fetch_commitments_of_traders(
        &self,
        symbol: &str,
        _: Option<(NaiveDate, NaiveDate)>,
    ) -> Result<CommitmentsOfTraders> {
        Ok(init!(CommitmentsOfTraders {
            symbol: symbol.to_string(),
            ..Default::default()
        }))
    }
}

#[async_trait::async_trait]
impl ProviderAdapter for Acme {
    fn as_corporate(&self) -> Option<&dyn CorporateProvider> {
        Some(self)
    }
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
    fn as_futures(&self) -> Option<&dyn FuturesProvider> {
        Some(self)
    }
}

fn acme_set() -> Arc<ProviderSet> {
    let id = [Provider::custom("acme")];
    Arc::new(ProviderSet::new(
        vec![Arc::new(Acme) as Arc<dyn ProviderAdapter>],
        Routes::new(Fetch::Sequential)
            .route(Capability::CORPORATE, id)
            .route(Capability::CRYPTO, id)
            .route(Capability::ECONOMIC, id)
            .route(Capability::FUTURES, id),
    ))
}

#[tokio::test]
async fn symbol_sentiment_reaches_a_custom_provider() {
    let sentiment = acme_set()
        .fetch(Capability::CORPORATE, |p| {
            let p = p.clone();
            async move {
                p.as_corporate()
                    .ok_or_else(|| p.not_supported(Operation::SymbolSentiment))?
                    .fetch_symbol_sentiment("AAPL")
                    .await
            }
        })
        .await
        .unwrap();

    assert_eq!(sentiment.label, Some(SentimentLabel::Bullish));
}

#[tokio::test]
async fn protocol_tvl_reaches_a_custom_provider() {
    let coin = CryptoCoin::with_providers("aave".into(), acme_set());

    assert_eq!(coin.tvl().await.unwrap().slug, "aave");
}

#[tokio::test]
async fn protocol_tvl_history_reaches_a_custom_provider() {
    let coin = CryptoCoin::with_providers("aave".into(), acme_set());

    assert_eq!(coin.tvl_history().await.unwrap()[0].tvl, 2.0);
}

#[tokio::test]
async fn crypto_trending_reaches_a_custom_provider() {
    let market = Market::with_providers(acme_set());

    let trending = market.crypto_trending().await.unwrap();

    assert_eq!(trending[0].id.as_deref(), Some("acme-coin"));
}

#[tokio::test]
async fn crypto_global_reaches_a_custom_provider() {
    let market = Market::with_providers(acme_set());

    assert_eq!(market.crypto_global().await.unwrap().markets, Some(7));
}

#[tokio::test]
async fn economic_release_dates_reach_a_custom_provider() {
    let releases = acme_set().economic_release_dates().await.unwrap();

    assert_eq!(releases[0].release_name, "Acme Index");
}

#[tokio::test]
async fn economic_latest_observation_reaches_a_custom_provider() {
    let observation = acme_set()
        .fetch(Capability::ECONOMIC, |p| {
            let p = p.clone();
            async move {
                p.as_economic()
                    .ok_or_else(|| p.not_supported(Operation::EconomicLatestObservation))?
                    .fetch_economic_latest_observation("CPI")
                    .await
            }
        })
        .await
        .unwrap();

    assert_eq!(observation.and_then(|o| o.value), Some(3.0));
}

#[tokio::test]
async fn treasury_auctions_reach_a_custom_provider() {
    let catalog = EconomicCatalog::with_providers(acme_set());

    let auctions = catalog
        .treasury_auctions(&TreasuryAuctionQuery::default())
        .await
        .unwrap();

    assert_eq!(auctions[0].cusip, "acme-cusip");
}

#[tokio::test]
async fn upcoming_auctions_reach_a_custom_provider() {
    let catalog = EconomicCatalog::with_providers(acme_set());

    let auctions = catalog.upcoming_auctions().await.unwrap();

    assert_eq!(auctions[0].cusip, "acme-upcoming");
}

#[test]
fn trait_return_models_build_from_defaults() {
    let spark = init!(crate::models::chart::spark::Spark {
        symbol: "X".into(),
        ..Default::default()
    });
    let sentiment = init!(SymbolSentiment {
        score: Some(0.5),
        ..Default::default()
    });
    let release = init!(crate::models::economic::ReleaseDate {
        release_id: 10,
        ..Default::default()
    });
    assert_eq!(spark.symbol, "X");
    assert_eq!(sentiment.label, None);
    assert_eq!(release.release_id, 10);
}

#[tokio::test]
async fn commitments_of_traders_reach_a_custom_provider() {
    let contract = FuturesContract::with_providers("GC=F".into(), acme_set());

    let cot = contract.commitments_of_traders(None).await.unwrap();

    assert_eq!(cot.symbol, "GC=F");
}

#[test]
fn a_custom_provider_builds_dividends_with_init() {
    use crate::models::chart::Dividend;

    let events = ChartEvents::from_parts(
        vec![init!(Dividend {
            timestamp: 7,
            amount: 0.5,
            provider_id: Some(Provider::custom("acme")),
            ..Dividend::default()
        })],
        Vec::new(),
        Vec::new(),
    );

    assert_eq!(events.to_dividends()[0].amount, 0.5);
}
