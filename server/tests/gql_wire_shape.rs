//! Guards the two independent naming layers on every `Gql*` type.
//!
//! REST handlers do not serde-serialize these structs — they execute a
//! GraphQL query and return async-graphql's JSON, so `#[graphql(rename_fields
//! = "camelCase")]` decides the bytes on the wire. Their `Deserialize` impl
//! runs in the opposite direction, parsing `serde_json::to_value` output of the
//! *library* models in `services/`. The two layers must be read separately:
//!
//! * `sdl_*` tests pin the wire names an API spec has to match.
//! * `roundtrip_*` tests pin the parse side. Every `Gql*` type here is
//!   `#[serde(default)]`, so a rename that stops matching the library's keys
//!   does not error — it silently yields zeroed data. These tests assert real
//!   values survive, which is the only way that failure mode shows up.

use std::sync::Arc;

use finance_query::Providers;
use finance_query_server::{
    AppState, FeedHub, StreamHub,
    cache::Cache,
    graphql::{
        self,
        types::{
            crypto::{GqlCoinQuote, GqlGlobalCryptoStats},
            indicators::GqlStochasticData,
            keyless::GqlCommitmentsOfTraders,
            scalars::EpochMillis,
            streaming::GqlPriceUpdate,
        },
    },
};
use serde_json::json;

/// Serialize a library model exactly as `services/` does, then parse it into
/// the GraphQL type the resolver returns.
fn relay<L, G>(library_json: serde_json::Value) -> G
where
    L: serde::de::DeserializeOwned + serde::Serialize,
    G: serde::de::DeserializeOwned,
{
    let library: L = serde_json::from_value(library_json)
        .expect("fixture should match the library model's own shape");
    let wire = serde_json::to_value(&library).expect("library model should serialize");
    serde_json::from_value(wire).expect("Gql type should parse the library model's output")
}

#[test]
fn roundtrip_commitments_of_traders_keeps_every_field() {
    let cot: GqlCommitmentsOfTraders =
        relay::<finance_query::cftc::CommitmentsOfTraders, _>(json!({
            "symbol": "GC=F",
            "marketAndExchangeName": "GOLD - COMMODITY EXCHANGE INC.",
            "cftcContractMarketCode": "088691",
            "observations": [{
                "reportDate": "2025-01-07",
                "openInterest": 441_234,
                "producerMerchantLong": 100_001,
                "producerMerchantShort": 100_002,
                "swapDealerLong": 100_003,
                "swapDealerShort": 100_004,
                "swapDealerSpread": 100_005,
                "managedMoneyLong": 100_006,
                "managedMoneyShort": 100_007,
                "managedMoneySpread": 100_008,
                "otherReportableLong": 100_009,
                "otherReportableShort": 100_010,
                "otherReportableSpread": 100_011,
                "totalReportableLong": 100_012,
                "totalReportableShort": 100_013,
                "nonreportableLong": 100_014,
                "nonreportableShort": 100_015,
            }],
        }));

    assert_eq!(cot.symbol, "GC=F");
    assert_eq!(
        cot.market_and_exchange_name,
        "GOLD - COMMODITY EXCHANGE INC."
    );
    assert_eq!(cot.cftc_contract_market_code, "088691");

    let obs = cot
        .observations
        .first()
        .expect("observations must survive the relay, not default to empty");
    assert_eq!(obs.report_date, "2025-01-07");
    assert_eq!(obs.open_interest, Some(441_234.0));
    assert_eq!(obs.producer_merchant_long, Some(100_001.0));
    assert_eq!(obs.producer_merchant_short, Some(100_002.0));
    assert_eq!(obs.swap_dealer_long, Some(100_003.0));
    assert_eq!(obs.swap_dealer_short, Some(100_004.0));
    assert_eq!(obs.swap_dealer_spread, Some(100_005.0));
    assert_eq!(obs.managed_money_long, Some(100_006.0));
    assert_eq!(obs.managed_money_short, Some(100_007.0));
    assert_eq!(obs.managed_money_spread, Some(100_008.0));
    assert_eq!(obs.other_reportable_long, Some(100_009.0));
    assert_eq!(obs.other_reportable_short, Some(100_010.0));
    assert_eq!(obs.other_reportable_spread, Some(100_011.0));
    assert_eq!(obs.total_reportable_long, Some(100_012.0));
    assert_eq!(obs.total_reportable_short, Some(100_013.0));
    assert_eq!(obs.nonreportable_long, Some(100_014.0));
    assert_eq!(obs.nonreportable_short, Some(100_015.0));
}

#[test]
fn roundtrip_coin_quote_keeps_every_field() {
    let quote: GqlCoinQuote = relay::<finance_query::coingecko::CoinQuote, _>(json!({
        "id": "bitcoin",
        "symbol": "BTC",
        "name": "Bitcoin",
        "price": 96_500.25,
        "marketCap": 1_910_000_000_000.0_f64,
        "changePercent24h": -1.75,
        "volume24h": 42_000_000_000.0_f64,
        "circulatingSupply": 19_800_000.0_f64,
        "image": "https://example.invalid/btc.png",
        "marketCapRank": 1,
    }));

    assert_eq!(quote.id, "bitcoin");
    assert_eq!(quote.symbol, "BTC");
    assert_eq!(quote.name, "Bitcoin");
    assert_eq!(quote.price, Some(96_500.25));
    assert_eq!(quote.market_cap, Some(1_910_000_000_000.0));
    assert_eq!(quote.change_percent_24h, Some(-1.75));
    assert_eq!(quote.volume_24h, Some(42_000_000_000.0));
    assert_eq!(quote.circulating_supply, Some(19_800_000.0));
    assert_eq!(
        quote.image.as_deref(),
        Some("https://example.invalid/btc.png")
    );
    assert_eq!(quote.market_cap_rank, Some(1));
}

#[test]
fn roundtrip_global_crypto_stats_keeps_every_field() {
    let stats: GqlGlobalCryptoStats =
        relay::<finance_query::coingecko::GlobalCryptoStats, _>(json!({
            "activeCryptocurrencies": 17_432,
            "markets": 1_180,
            "totalMarketCapUsd": 3_400_000_000_000.0_f64,
            "totalVolumeUsd": 155_000_000_000.0_f64,
            "btcDominance": 56.25,
            "ethDominance": 12.5,
            "marketCapChangePercent24hUsd": -0.85,
        }));

    assert_eq!(stats.active_cryptocurrencies, Some(17_432));
    assert_eq!(stats.markets, Some(1_180));
    assert_eq!(stats.total_market_cap_usd, Some(3_400_000_000_000.0));
    assert_eq!(stats.total_volume_usd, Some(155_000_000_000.0));
    assert_eq!(stats.btc_dominance, Some(56.25));
    assert_eq!(stats.eth_dominance, Some(12.5));
    assert_eq!(stats.market_cap_change_percent_24h_usd, Some(-0.85));
}

#[test]
fn roundtrip_stochastic_keeps_k_and_d() {
    let stoch: GqlStochasticData = relay::<finance_query::StochasticData, _>(json!({
        "k": 82.5,
        "d": 78.25,
    }));

    assert_eq!(stoch.k, Some(82.5));
    assert_eq!(stoch.d, Some(78.25));
}

#[tokio::test]
async fn sdl_field_names_are_the_graphql_spelling_not_the_serde_one() {
    let state = AppState {
        cache: Cache::new(None).await,
        stream_hub: StreamHub::new(),
        feed_hub: FeedHub::new(),
        providers: Arc::new(
            Providers::builder()
                .providers([])
                .build()
                .await
                .expect("an empty provider set builds"),
        ),
    };
    let sdl = graphql::build_schema(state).sdl();

    // Every name here is what a REST response actually contains, and differs
    // from what the type's serde attributes alone would suggest.
    for expected in [
        "reportDate: String!",
        "openInterest: Float",
        "producerMerchantLong: Float",
        "marketAndExchangeName: String!",
        "cftcContractMarketCode: String!",
        // async-graphql capitalises the digit-led segment; serde's camelCase
        // would leave it as `...24h` / `...24hUsd`.
        "changePercent24h: Float",
        "marketCapChangePercent24hUsd: Float",
        // Named explicitly so the wire matches the library's serde keys.
        "averageDailyVolume3m: JSON",
        "averageDailyVolume10d: JSON",
        "upLast7d: JSON",
        "upLast30d: JSON",
        "downLast7d: JSON",
        "downLast30d: JSON",
        "downLast90d: JSON",
        "\tk: Float",
        "\td: Float",
        // `gmt_offset`, camelCased by async-graphql.
        "gmtOffset: Int",
        // Epoch milliseconds overflow GraphQL's 32-bit `Int`.
        "timestampMs: EpochMillis",
        "reportDate: EpochMillis",
        "scalar EpochMillis",
    ] {
        assert!(
            sdl.contains(expected),
            "live schema is missing `{expected}` — an API spec generated from \
             serde attributes alone would disagree with the wire here"
        );
    }
}

#[test]
fn epoch_millis_round_trips_a_current_timestamp_as_a_json_number() {
    use async_graphql::{ScalarType, Value};

    let millis = 1_774_040_720_000_i64;
    assert!(millis > i64::from(i32::MAX));

    let parsed = EpochMillis::parse(Value::from(millis)).unwrap();
    assert_eq!(parsed, EpochMillis(millis));
    assert_eq!(
        serde_json::to_value(parsed.to_value()).unwrap(),
        json!(millis)
    );
    assert!(EpochMillis::parse(Value::from("1774040720000")).is_err());
}

#[test]
fn price_update_carries_timestamp_ms_as_epoch_millis() {
    let update = finance_query::init!(finance_query::streaming::PriceUpdate {
        timestamp_ms: Some(1_774_040_720_000),
        ..Default::default()
    });

    assert_eq!(
        GqlPriceUpdate::from(update).timestamp_ms,
        Some(EpochMillis(1_774_040_720_000))
    );
}

#[tokio::test]
async fn backtest_trade_side_and_signal_direction_are_snake_case_on_the_wire() {
    use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
    use finance_query_server::graphql::types::backtest::GqlTrade;

    struct Root;
    #[Object]
    impl Root {
        async fn trade(&self) -> GqlTrade {
            let signal = |direction: &str| json!({"direction": direction, "strength": 1.0, "timestamp": 0, "price": 1.0});
            serde_json::from_value(json!({
                "side": "short", "entryTimestamp": 0, "exitTimestamp": 1,
                "entryPrice": 1.0, "exitPrice": 1.0, "quantity": 1.0, "entryQuantity": 1.0,
                "commission": 0.0, "transactionTax": 0.0, "pnl": 0.0, "netReturn": 0.0,
                "dividendIncome": 0.0, "unreinvestedDividends": 0.0, "financingCost": 0.0,
                "entrySignal": signal("scale_in"), "exitSignal": signal("exit"),
                "tags": [], "isPartial": false, "scaleSequence": 0,
            }))
            .expect("a library-shaped trade parses")
        }
    }

    let schema = Schema::build(Root, EmptyMutation, EmptySubscription).finish();
    let response = schema
        .execute("{ trade { side entrySignal { direction } exitSignal { direction } } }")
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(
        response.data.into_json().expect("data"),
        json!({"trade": {
            "side": "short",
            "entrySignal": {"direction": "scale_in"},
            "exitSignal": {"direction": "exit"},
        }})
    );
}
