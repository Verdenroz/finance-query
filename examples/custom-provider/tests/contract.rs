use std::sync::Arc;

use finance_query::*;
use finance_query::{
    CalendarProvider, Capability, ChartProvider, CommoditiesProvider, CorporateProvider,
    CryptoProvider, DiscoveryProvider, EconomicProvider, FilingsProvider, ForexProvider,
    FundamentalsProvider, FuturesProvider, IndicesProvider, MarketProvider, OptionsProvider,
    Provider, ProviderAdapter, ProviderCore, Providers, QuoteProvider, Result, async_trait, init,
};

fn day(of_month: u32) -> finance_query::NaiveDate {
    finance_query::NaiveDate::from_ymd_opt(2025, 1, of_month).unwrap()
}

struct Demo;

impl ProviderCore for Demo {
    fn id(&self) -> Provider {
        Provider::custom("demo")
    }
}

impl ProviderAdapter for Demo {
    fn as_quote(&self) -> Option<&dyn QuoteProvider> {
        Some(self)
    }
    fn as_chart(&self) -> Option<&dyn ChartProvider> {
        Some(self)
    }
    fn as_fundamentals(&self) -> Option<&dyn FundamentalsProvider> {
        Some(self)
    }
    fn as_corporate(&self) -> Option<&dyn CorporateProvider> {
        Some(self)
    }
    fn as_options(&self) -> Option<&dyn OptionsProvider> {
        Some(self)
    }
    fn as_filings(&self) -> Option<&dyn FilingsProvider> {
        Some(self)
    }
    fn as_discovery(&self) -> Option<&dyn DiscoveryProvider> {
        Some(self)
    }
    fn as_calendar(&self) -> Option<&dyn CalendarProvider> {
        Some(self)
    }
    fn as_market(&self) -> Option<&dyn MarketProvider> {
        Some(self)
    }
    fn as_crypto(&self) -> Option<&dyn CryptoProvider> {
        Some(self)
    }
    fn as_economic(&self) -> Option<&dyn EconomicProvider> {
        Some(self)
    }
    fn as_forex(&self) -> Option<&dyn ForexProvider> {
        Some(self)
    }
    fn as_indices(&self) -> Option<&dyn IndicesProvider> {
        Some(self)
    }
    fn as_futures(&self) -> Option<&dyn FuturesProvider> {
        Some(self)
    }
    fn as_commodities(&self) -> Option<&dyn CommoditiesProvider> {
        Some(self)
    }
}

#[async_trait]
impl QuoteProvider for Demo {
    async fn fetch_quote(&self, _symbol: &str) -> Result<QuoteSummaryResponse> {
        Ok(QuoteSummaryResponse::default())
    }
}

#[async_trait]
impl ChartProvider for Demo {
    async fn fetch_chart(&self, _s: &str, _i: Interval, _r: TimeRange) -> Result<Chart> {
        let candle = init!(Candle {
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            ..Candle::default()
        });
        Ok(init!(Chart {
            candles: vec![candle],
            ..Chart::default()
        }))
    }
    async fn fetch_spark(
        &self,
        _s: &[&str],
        _i: Interval,
        _r: TimeRange,
    ) -> Result<Vec<(String, Spark)>> {
        let spark = init!(Spark {
            symbol: "AAPL".to_string(),
            meta: ChartMeta::default(),
            timestamps: vec![1],
            closes: vec![1.0],
            interval: None,
            range: None,
        });
        Ok(vec![("AAPL".to_string(), spark)])
    }
}

#[async_trait]
impl FundamentalsProvider for Demo {
    async fn fetch_financials(
        &self,
        symbol: &str,
        stmt_type: StatementType,
        frequency: Frequency,
    ) -> Result<FinancialStatement> {
        Ok(init!(FinancialStatement {
            symbol: symbol.to_string(),
            statement_type: stmt_type,
            frequency,
            statement: Default::default(),
            provider_id: Some(self.id()),
        }))
    }
}

#[async_trait]
impl CorporateProvider for Demo {
    async fn fetch_news(&self, _s: &str) -> Result<Vec<News>> {
        Ok(vec![News::default()])
    }
    async fn fetch_events(&self, _s: &str) -> Result<ChartEvents> {
        Ok(ChartEvents::default())
    }
}

#[async_trait]
impl OptionsProvider for Demo {
    async fn fetch_options(
        &self,
        _s: &str,
        _d: Option<finance_query::NaiveDate>,
    ) -> Result<Options> {
        let call = init!(OptionContract {
            contract_symbol: "C".to_string(),
            strike: 10.0,
            expiration: Some(day(1)),
            ..OptionContract::default()
        });
        let put = init!(OptionContract {
            contract_symbol: "P".to_string(),
            strike: 9.0,
            expiration: Some(day(1)),
            ..OptionContract::default()
        });
        Ok(Options::from_contracts(
            "AAPL",
            vec![day(1), day(2)],
            vec![call],
            vec![put],
        ))
    }
}

#[async_trait]
impl FilingsProvider for Demo {
    async fn fetch_filings(&self, _s: &str) -> Result<ProviderFilings> {
        Ok(ProviderFilings::default())
    }
}

#[async_trait]
impl DiscoveryProvider for Demo {
    async fn fetch_symbol_search(&self, _q: &str, _l: u32) -> Result<Vec<SymbolMatch>> {
        Ok(vec![SymbolMatch::default()])
    }
}

#[async_trait]
impl CalendarProvider for Demo {
    async fn fetch_market_calendar(
        &self,
        _k: CalendarKind,
        _r: Option<(finance_query::NaiveDate, finance_query::NaiveDate)>,
    ) -> Result<Vec<MarketCalendarEntry>> {
        Ok(vec![])
    }
}

#[async_trait]
impl MarketProvider for Demo {
    async fn fetch_market_movers(&self, _d: MoverDirection) -> Result<Vec<MoverQuote>> {
        Ok(vec![MoverQuote::default()])
    }
}

#[async_trait]
impl CryptoProvider for Demo {
    async fn fetch_crypto_quote(&self, _id: &str, _vs: &str) -> Result<CryptoQuote> {
        Ok(CryptoQuote::default())
    }
}

#[async_trait]
impl EconomicProvider for Demo {
    async fn fetch_economic_series(&self, _id: &str) -> Result<EconomicSeries> {
        Ok(EconomicSeries::default())
    }
}

#[async_trait]
impl ForexProvider for Demo {
    async fn fetch_forex_quote(&self, _f: &str, _t: &str) -> Result<ForexQuote> {
        Ok(ForexQuote::default())
    }
}

#[async_trait]
impl IndicesProvider for Demo {
    async fn fetch_index_quote(&self, _s: &str) -> Result<IndexQuote> {
        Ok(IndexQuote::default())
    }
}

#[async_trait]
impl FuturesProvider for Demo {
    async fn fetch_futures_quote(&self, _s: &str) -> Result<FuturesQuote> {
        Ok(FuturesQuote::default())
    }
}

#[async_trait]
impl CommoditiesProvider for Demo {
    async fn fetch_commodity_quote(&self, _s: &str) -> Result<CommodityQuote> {
        Ok(CommodityQuote::default())
    }
}

async fn providers() -> Result<Providers> {
    let id = Provider::custom("demo");
    Providers::builder()
        .with_adapter(Arc::new(Demo))
        .route(Capability::CRYPTO, [id])
        .route(Capability::FOREX, [id])
        .route(Capability::ECONOMIC, [id])
        .route(Capability::QUOTE, [id])
        .build()
        .await
}

#[tokio::test]
async fn routes_reach_the_outside_adapter() {
    let p = providers().await.unwrap();
    p.crypto("btc").quote("usd").await.unwrap();
    p.forex("EUR", "USD").quote().await.unwrap();
    p.economic("X").series().await.unwrap();
    let opts = Demo.fetch_options("AAPL", None).await.unwrap();
    assert_eq!(opts.calls().len(), 1);
    assert_eq!(opts.puts().len(), 1);
    assert_eq!(opts.expiration_dates(), [day(1), day(2)]);
    let sparks = Demo
        .fetch_spark(&["AAPL"], Interval::OneDay, TimeRange::FiveDays)
        .await
        .unwrap();
    assert_eq!(sparks.len(), 1);
    let caps = Demo.capabilities();
    assert!(caps.contains(Capability::QUOTE));
    assert!(
        caps.contains(Capability::CRYPTO),
        "crypto missing from derived capabilities"
    );
    assert!(
        caps.contains(Capability::FOREX),
        "forex missing from derived capabilities"
    );
    assert!(
        caps.contains(Capability::ECONOMIC),
        "economic missing from derived capabilities"
    );
}
