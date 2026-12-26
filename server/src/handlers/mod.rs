//! REST route handlers, one module per domain. Mirrors the domain split
//! already used by `finance_query_server::services` and by
//! `mcp/src/tools/`. `support`/`gql_bridge` hold helpers shared
//! across 2+ domain modules; anything used by only one domain lives there
//! instead.

mod analysis;
mod backtest;
mod calendar;
mod chart;
mod commodity_futures;
mod crypto;
mod discovery_extra;
mod edgar;
mod events;
mod feeds;
mod feeds_stream;
mod filings;
mod financials;
mod forex;
mod fred;
mod fundamentals_ttm;
mod gql_bridge;
mod holders;
mod indicators;
mod keyless;
mod market;
mod metadata;
mod news;
mod options;
mod quote;
mod risk;
mod screener;
mod search;
mod sector;
mod stream;
mod support;
mod system;
#[cfg(test)]
mod test_support;
mod transcripts;
mod treasury;

pub(crate) use system::metrics_middleware;

use axum::{
    Router,
    routing::{get, post},
};

/// API routes
pub(crate) fn api_routes() -> Router {
    Router::new()
        // Routes are sorted alphabetically by path.
        // GET /v2/analysis/{symbol}/{analysis_type}
        .route(
            "/analysis/{symbol}/{analysis_type}",
            get(analysis::get_analysis),
        )
        // GET /v2/capital-gains/{symbol}?range=<str>
        .route("/capital-gains/{symbol}", get(events::get_capital_gains))
        // GET /v2/capital-gains?symbols=<csv>&range=<str>
        .route("/capital-gains", get(events::get_batch_capital_gains))
        .route("/calendar", get(calendar::get_calendar))
        // GET /v2/cftc/cot/{symbol}
        .route(
            "/cftc/cot/{symbol}",
            get(keyless::get_commitments_of_traders),
        )
        // GET /v2/chart/{symbol}?interval=<str>&range=<str>&events=<bool>&patterns=<bool>
        .route("/chart/{symbol}", get(chart::get_chart))
        // GET /v2/charts?symbols=<csv>&interval=<str>&range=<str>&patterns=<bool>
        .route("/charts", get(chart::get_batch_charts))
        // GET /v2/commodities/{symbol}
        .route(
            "/commodities/{symbol}",
            get(commodity_futures::get_commodity),
        )
        // GET /v2/company-profile/{symbol} (Yahoo, Alpha Vantage, or FMP)
        .route(
            "/company-profile/{symbol}",
            get(analysis::get_company_profile),
        )
        // GET /v2/crypto/coins?vsCurrency=<str>&count=<u32>
        .route("/crypto/coins", get(crypto::get_crypto_coins))
        // GET /v2/crypto/coins/{id}?vsCurrency=<str>
        .route("/crypto/coins/{id}", get(crypto::get_crypto_coin))
        // GET /v2/crypto/trending
        .route("/crypto/trending", get(crypto::get_crypto_trending))
        // GET /v2/crypto/global
        .route("/crypto/global", get(crypto::get_crypto_global))
        // GET /v2/crypto/search?query=<str>
        .route("/crypto/search", get(crypto::get_crypto_search))
        // GET /v2/crypto/news?limit=<u32>
        .route("/crypto/news", get(crypto::get_crypto_news))
        // GET /v2/currencies
        .route("/currencies", get(metadata::get_currencies))
        // GET /v2/dividends/{symbol}?range=<str>
        .route("/dividends/{symbol}", get(events::get_dividends))
        // GET /v2/dividends?symbols=<csv>&range=<str>
        .route("/dividends", get(events::get_batch_dividends))
        // GET /v2/earnings-surprises/{symbol} (currently FMP and Alpha Vantage)
        .route(
            "/earnings-surprises/{symbol}",
            get(analysis::get_earnings_surprises),
        )
        // GET /v2/earnings-transcript/{symbol}?quarter=<str>&year=<i32> (Yahoo or Alpha Vantage)
        .route(
            "/earnings-transcript/{symbol}",
            get(analysis::get_earnings_transcript),
        )
        // GET /v2/edgar/cik/{symbol}
        .route("/edgar/cik/{symbol}", get(edgar::get_edgar_cik))
        // GET /v2/edgar/facts/{symbol}
        .route("/edgar/facts/{symbol}", get(edgar::get_edgar_facts))
        // GET /v2/edgar/search?q=<string>&forms=<csv>&startDate=<date>&endDate=<date>
        .route("/edgar/search", get(edgar::get_edgar_search))
        // GET /v2/edgar/submissions/{symbol}
        .route(
            "/edgar/submissions/{symbol}",
            get(edgar::get_edgar_submissions),
        )
        // GET /v2/etf-profile/{symbol}
        .route("/etf-profile/{symbol}", get(analysis::get_etf_profile))
        // GET /v2/exchanges
        .route("/exchanges", get(metadata::get_exchanges))
        // GET /v2/fear-and-greed
        .route("/fear-and-greed", get(market::get_fear_and_greed))
        // GET /v2/feeds?sources=<csv>&formType=<str>
        .route("/feeds", get(feeds::get_feeds))
        // GET /v2/feeds/stream - WebSocket continuous RSS/Atom feed entries
        .route("/feeds/stream", get(feeds_stream::ws_feeds_stream_handler))
        // GET /v2/filings/{symbol}/congressional-trades (FMP, falling back
        // to keyless House PTR disclosures)
        .route(
            "/filings/{symbol}/congressional-trades",
            get(filings::get_congressional_trades),
        )
        // GET /v2/filings/{symbol}/fails-to-deliver
        .route(
            "/filings/{symbol}/fails-to-deliver",
            get(filings::get_fails_to_deliver),
        )
        // GET /v2/filings/{symbol}/risk-factors (EDGAR, falling back to Massive)
        .route(
            "/filings/{symbol}/risk-factors",
            get(filings::get_risk_factors),
        )
        // GET /v2/filings/{symbol}/sections?accessionNumber=<str>&form=<ten-k|ten-q|eight-k>
        .route(
            "/filings/{symbol}/sections",
            get(filings::get_filing_sections),
        )
        // GET /v2/financials/{symbol}/{statement}?frequency=<annual|quarterly>
        .route(
            "/financials/{symbol}/{statement}",
            get(financials::get_financials),
        )
        // GET /v2/financials?symbols=<csv>&statement=<str>&frequency=<str>
        .route("/financials", get(financials::get_batch_financials))
        // GET /v2/forex/{from}/{to}
        .route("/forex/{from}/{to}", get(forex::get_forex))
        // GET /v2/forex/news?limit=<u32> (currently FMP only)
        .route("/forex/news", get(forex::get_forex_news))
        // GET /v2/fred/series/{id}
        .route("/fred/series/{id}", get(fred::get_fred_series))
        // GET /v2/fred/treasury-yields?year=<u32>
        .route("/fred/treasury-yields", get(fred::get_fred_treasury_yields))
        // GET /v2/futures/{symbol}
        .route("/futures/{symbol}", get(commodity_futures::get_futures))
        // GET /v2/gdelt/news/{symbol}
        .route("/gdelt/news/{symbol}", get(keyless::get_gdelt_news))
        // GET /v2/health - version-prefixed health check
        .route("/health", get(system::health_check))
        // GET /v2/holders/{symbol}/{holder_type}
        .route("/holders/{symbol}/{holder_type}", get(holders::get_holders))
        // GET /v2/hours
        .route("/hours", get(metadata::get_hours))
        // GET /v2/indicators/{symbol}?interval=<str>&range=<str>
        .route("/indicators/{symbol}", get(indicators::get_indicators))
        // GET /v2/indicators?symbols=<csv>&interval=<str>&range=<str>
        .route("/indicators", get(indicators::get_batch_indicators))
        // GET /v2/index-constituents/{symbol}
        .route(
            "/index-constituents/{symbol}",
            get(commodity_futures::get_index_constituents),
        )
        // GET /v2/indices?format=<raw|pretty|both>
        .route("/indices", get(market::get_indices))
        // GET /v2/industries/{industry}
        .route("/industries/{industry}", get(sector::get_industry))
        // GET /v2/lookup?q=<string>&type=<string>&count=<u32>&logo=<bool>
        .route("/lookup", get(search::lookup))
        // GET /v2/market-calendar?kind=<str>&from=<date>&to=<date>
        .route("/market-calendar", get(market::get_market_calendar))
        // GET /v2/market-summary
        .route("/market-summary", get(market::get_market_summary))
        // GET /v2/news?count=<u32>
        .route("/news", get(news::get_general_news))
        // GET /v2/news/{symbol}?count=<u32>
        .route("/news/{symbol}", get(news::get_news))
        // GET /v2/options/{symbol}?date=<i64>
        .route("/options/{symbol}", get(options::get_options))
        // GET /v2/options?symbols=<csv>&date=<i64>
        .route("/options", get(options::get_batch_options))
        // GET /v2/ping - version-prefixed ping
        .route("/ping", get(system::ping))
        // GET /v2/press-releases/{symbol}?limit=<u32>
        .route("/press-releases/{symbol}", get(news::get_press_releases))
        // GET /v2/price-target-consensus/{symbol}
        // GET /v2/short-volume/{symbol}?fields=&limit=&cursor=
        .route(
            "/short-volume/{symbol}",
            get(fundamentals_ttm::get_short_volume),
        )
        // GET /v2/crypto/coins/{id}/tvl?fields=
        .route(
            "/crypto/coins/{id}/tvl",
            get(discovery_extra::get_protocol_tvl),
        )
        // GET /v2/crypto/coins/{id}/tvl-history?fields=&limit=&cursor=
        .route(
            "/crypto/coins/{id}/tvl-history",
            get(discovery_extra::get_protocol_tvl_history),
        )
        // GET /v2/symbol-details/{symbol}?fields=
        .route(
            "/symbol-details/{symbol}",
            get(discovery_extra::get_symbol_details),
        )
        // GET /v2/indices/{symbol}/constituent-changes?fields=&limit=&cursor=
        .route(
            "/indices/{symbol}/constituent-changes",
            get(discovery_extra::get_index_constituent_changes),
        )
        // GET /v2/sector-performance/history?fields=&limit=
        .route(
            "/sector-performance/history",
            get(discovery_extra::get_sector_performance_history),
        )
        // GET /v2/grading-actions/{symbol}?fields=&limit=&cursor=
        .route(
            "/grading-actions/{symbol}",
            get(fundamentals_ttm::get_grading_actions),
        )
        // GET /v2/executive-compensation/{symbol}?fields=&limit=&cursor=
        .route(
            "/executive-compensation/{symbol}",
            get(fundamentals_ttm::get_executive_compensation),
        )
        // GET /v2/price-target-summary/{symbol}?fields=
        .route(
            "/price-target-summary/{symbol}",
            get(fundamentals_ttm::get_price_target_summary),
        )
        // GET /v2/key-metrics-ttm/{symbol}?fields=
        .route(
            "/key-metrics-ttm/{symbol}",
            get(fundamentals_ttm::get_key_metrics_ttm),
        )
        // GET /v2/ratios-ttm/{symbol}?fields=
        .route(
            "/ratios-ttm/{symbol}",
            get(fundamentals_ttm::get_ratios_ttm),
        )
        .route(
            "/price-target-consensus/{symbol}",
            get(analysis::get_price_target_consensus),
        )
        // GET /v2/quote/{symbol}?logo=<bool>
        .route("/quote/{symbol}", get(quote::get_quote))
        // GET /v2/quote-type/{symbol}
        .route("/quote-type/{symbol}", get(metadata::get_quote_type))
        // GET /v2/quotes?symbols=<csv>&logo=<bool>
        .route("/quotes", get(quote::get_quotes))
        // GET /v2/rating-consensus/{symbol}
        .route(
            "/rating-consensus/{symbol}",
            get(analysis::get_rating_consensus),
        )
        // GET /v2/recommendations/{symbol}?limit=<u32>
        .route(
            "/recommendations/{symbol}",
            get(analysis::get_recommendations),
        )
        // GET /v2/recommendations?symbols=<csv>&limit=<u32>
        .route("/recommendations", get(analysis::get_batch_recommendations))
        // GET /v2/risk/{symbol}?interval=<str>&range=<str>&benchmark=<str>
        .route("/risk/{symbol}", get(risk::get_risk))
        // GET /v2/screeners/{screener}?count=<u32>
        .route("/screeners/{screener}", get(screener::get_screeners))
        // GET /v2/screeners/fields?quoteType=equity|mutualfund
        .route("/screeners/fields", get(screener::get_screener_fields))
        // POST /v2/screeners/custom
        .route("/screeners/custom", post(screener::post_custom_screener))
        // POST /v2/backtest/{symbol}
        .route("/backtest/{symbol}", post(backtest::run_backtest))
        // GET /v2/search?q=<string>&hits=<u32>
        .route("/search", get(search::search))
        // GET /v2/sector-pe
        .route("/sector-pe", get(market::get_sector_pe))
        // GET /v2/sector-performance
        .route("/sector-performance", get(market::get_sector_performance))
        // GET /v2/sectors/{sector}
        .route("/sectors/{sector}", get(sector::get_sector))
        // GET /v2/spark?symbols=<csv>&interval=<str>&range=<str>
        .route("/spark", get(chart::get_spark))
        // GET /v2/splits/{symbol}?range=<str>
        .route("/splits/{symbol}", get(events::get_splits))
        // GET /v2/splits?symbols=<csv>&range=<str>
        .route("/splits", get(events::get_batch_splits))
        // GET /v2/stream - WebSocket real-time price streaming
        .route("/stream", get(stream::ws_stream_handler))
        // GET /v2/transcripts/{symbol}?quarter=<str>&year=<i32>
        .route("/transcripts/{symbol}", get(transcripts::get_transcript))
        // GET /v2/transcripts/{symbol}/all?limit=<usize>
        .route(
            "/transcripts/{symbol}/all",
            get(transcripts::get_transcripts),
        )
        // GET /v2/treasury/auctions?securityType=<str>&securityTerm=<str>&from=<date>&to=<date>&count=<u32>
        .route("/treasury/auctions", get(treasury::get_treasury_auctions))
        // GET /v2/treasury/auctions/upcoming
        .route(
            "/treasury/auctions/upcoming",
            get(treasury::get_upcoming_auctions),
        )
        // GET /v2/trending?region=<str>
        .route("/trending", get(market::get_trending))
        // GET /v2/metrics - Prometheus metrics endpoint
        .route("/metrics", get(system::get_metrics))
        // A nested router without its own fallback bypasses its layers on a miss.
        .fallback(finance_query_server::rejections::not_found)
}

#[cfg(test)]
mod complexity_tests {
    use super::*;
    use axum::{Extension, body::Body, http::Request};
    use finance_query_server::{graphql, limits::MAX_BATCH};
    use tower::ServiceExt;

    #[tokio::test]
    async fn every_batch_route_fits_the_complexity_limit_at_the_batch_cap() {
        let state = test_support::empty_state().await;
        let app = api_routes()
            .layer(Extension(graphql::build_schema(state.clone())))
            .layer(Extension(state));
        let symbols: Vec<String> = (0..MAX_BATCH).map(|i| format!("S{i}")).collect();
        let symbols = symbols.join(",");
        for route in [
            "capital-gains",
            "charts",
            "dividends",
            "financials?statement=income&",
            "indicators",
            "options",
            "quotes",
            "recommendations",
            "spark",
            "splits",
            "calendar",
        ] {
            let uri = match route.split_once('?') {
                Some((path, query)) => format!("/{path}?{query}symbols={symbols}"),
                None => format!("/{route}?symbols={symbols}"),
            };
            let request = Request::get(&uri).body(Body::empty()).unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8_lossy(&body);
            assert_ne!(
                status,
                axum::http::StatusCode::BAD_REQUEST,
                "{route}: {body}"
            );
            assert!(!body.contains("too complex"), "{route}: {body}");
            assert!(!body.contains("nested too deep"), "{route}: {body}");
        }
    }
}
