//! Dated stock-directory pages, dated ticker details, ticker changes and
//! stock-type codes.

use super::{TickerDetailsResponseDTO, TickerRefDTO, delisting_seconds, details_to_canonical};
use crate::adapters::massive::client::PathRule;
use crate::adapters::massive::models::{PaginatedResponseDTO, StockTypeDTO};
use crate::adapters::massive::{build_client, invalid_page};
use finance_query_base::init;
use finance_query_base::providers::stock_listing::date;
use finance_query_base::support::common::dates::parse_date;
use finance_query_base::support::common::numbers::parse_cik;
use finance_query_base::{
    FinanceError, ListingStatus, PageCursor, PageMetadata, Provider, ProviderPage, Result,
    StockListing, StockListingRequest, StockType, SymbolDetails, TickerChange,
};

fn delisting(value: Option<&str>) -> Result<Option<i64>> {
    value
        .map(|value| delisting_seconds(value).ok_or_else(|| invalid_page("delisted_utc")))
        .transpose()
}

/// Rows keep the provider's reported status, locale and type rather than the
/// request's filters, which Massive applies as of the queried date.
fn listing_to_canonical(row: TickerRefDTO) -> Result<StockListing> {
    let symbol = row
        .ticker
        .filter(|ticker| !ticker.is_empty())
        .ok_or_else(|| invalid_page("ticker"))?;
    if let Some(list_date) = &row.list_date {
        date(list_date).map_err(|_| invalid_page("list_date"))?;
    }
    let delisted_at = delisting(row.delisted_utc.as_deref())?;
    Ok(init!(StockListing {
        symbol,
        name: row.name,
        exchange: row.primary_exchange,
        stock_type: row.asset_type,
        locale: row.locale,
        active: row.active,
        cik: row.cik.as_deref().and_then(parse_cik),
        composite_figi: row.composite_figi,
        share_class_figi: row.share_class_figi,
        list_date: row.list_date.as_deref().and_then(parse_date),
        delisted_at,
    }))
}

fn stock_type_to_canonical(row: StockTypeDTO) -> Result<StockType> {
    if row.code.is_empty() {
        return Err(invalid_page("code"));
    }
    Ok(init!(StockType {
        code: row.code,
        description: row.description,
        asset_class: row.asset_class,
        locale: row.locale,
    }))
}

/// Massive omits `results` on an empty page, so absence is only valid when a
/// count says zero.
fn page_rows<T>(
    results: Option<Vec<T>>,
    results_count: Option<usize>,
    count: Option<usize>,
) -> Result<Vec<T>> {
    match results {
        Some(rows) => Ok(rows),
        None if results_count == Some(0) || count == Some(0) => Ok(Vec::new()),
        None => Err(invalid_page("results")),
    }
}

pub(crate) async fn fetch_stock_listings_page(
    request: &StockListingRequest,
    cursor: Option<&PageCursor>,
) -> Result<ProviderPage<StockListing>> {
    if request.locale().is_empty() || request.stock_type().is_some_and(str::is_empty) {
        return Err(FinanceError::invalid_parameter(
            "stock_listings",
            "locale and stock type must not be empty",
        ));
    }
    let client = build_client()?;
    let active = (request.status() == ListingStatus::Active).to_string();
    let as_of = request.as_of().to_string();
    let limit = request.page_size().to_string();
    let mut params = vec![
        ("market", "stocks"),
        ("locale", request.locale()),
        ("active", active.as_str()),
        ("date", as_of.as_str()),
        ("limit", limit.as_str()),
        ("sort", "ticker"),
        ("order", "asc"),
    ];
    if let Some(kind) = request.stock_type() {
        params.push(("type", kind));
    }
    let path = "/v3/reference/tickers";
    let (body, current): (PaginatedResponseDTO<TickerRefDTO>, _) =
        client.page(path, &params, PathRule::Exact, cursor).await?;
    let items = page_rows(body.results, body.results_count, body.count)?
        .into_iter()
        .map(listing_to_canonical)
        .collect::<Result<Vec<_>>>()?;
    let next = client.continuation(body.next_url, path, &params, PathRule::Exact, &current)?;
    Ok(init!(ProviderPage {
        results_count: body.results_count,
        metadata: Some(init!(PageMetadata {
            request_id: body.request_id,
            query_count: body.query_count,
            reported_symbol: body.ticker,
            adjusted: body.adjusted,
            ..PageMetadata::default()
        })),
        ..ProviderPage::new(items, Provider::Massive, next)
    }))
}

pub(crate) async fn fetch_symbol_details_at(
    symbol: &str,
    as_of: chrono::NaiveDate,
) -> Result<SymbolDetails> {
    if symbol.is_empty() || symbol == "." || symbol == ".." {
        return Err(FinanceError::invalid_parameter(
            "symbol",
            "stock symbol is required",
        ));
    }
    let client = build_client()?;
    let path = format!(
        "/v3/reference/tickers/{}",
        finance_query_base::support::common::encode_path_segment(symbol)
    );
    let (body, _): (TickerDetailsResponseDTO, _) = client
        .page(
            &path,
            &[("date", as_of.to_string().as_str())],
            PathRule::Exact,
            None,
        )
        .await?;
    if !body
        .results
        .as_ref()
        .and_then(|r| r.ticker.as_deref())
        .is_some_and(|ticker| ticker.eq_ignore_ascii_case(symbol))
    {
        return Err(invalid_page("ticker"));
    }
    if let Some(list_date) = body.results.as_ref().and_then(|r| r.list_date.as_ref()) {
        date(list_date).map_err(|_| invalid_page("list_date"))?;
    }
    delisting(
        body.results
            .as_ref()
            .and_then(|r| r.delisted_utc.as_deref()),
    )?;
    details_to_canonical(symbol, body)
}

#[derive(serde::Deserialize)]
struct TickerEventsDTO {
    results: Option<TickerEventsResultDTO>,
}
#[derive(serde::Deserialize)]
struct TickerEventsResultDTO {
    #[serde(default)]
    events: Vec<TickerEventDTO>,
}
#[derive(serde::Deserialize)]
struct TickerEventDTO {
    #[serde(rename = "type")]
    kind: Option<String>,
    date: Option<String>,
    ticker_change: Option<TickerChangeDTO>,
}
#[derive(serde::Deserialize)]
struct TickerChangeDTO {
    ticker: Option<String>,
}

pub(crate) async fn fetch_ticker_changes(id: &str) -> Result<Vec<TickerChange>> {
    if id.is_empty() || id == "." || id == ".." {
        return Err(FinanceError::invalid_parameter(
            "id",
            "a ticker or composite FIGI is required",
        ));
    }
    let client = build_client()?;
    let path = format!(
        "/vX/reference/tickers/{}/events",
        finance_query_base::support::common::encode_path_segment(id)
    );
    let (body, _): (TickerEventsDTO, _) = client
        .page(&path, &[("types", "ticker_change")], PathRule::Exact, None)
        .await?;
    let mut changes = body
        .results
        .ok_or_else(|| invalid_page("results"))?
        .events
        .into_iter()
        .filter(|event| event.kind.as_deref() == Some("ticker_change"))
        .map(|event| {
            let day = event
                .date
                .as_deref()
                .filter(|d| date(d).is_ok())
                .and_then(parse_date);
            let ticker = event
                .ticker_change
                .and_then(|change| change.ticker)
                .filter(|t| !t.is_empty());
            match (day, ticker) {
                (Some(day), Some(ticker)) => Ok(init!(TickerChange { date: day, ticker })),
                _ => Err(invalid_page("ticker_change")),
            }
        })
        .collect::<Result<Vec<_>>>()?;
    changes.sort_by_key(|change| change.date);
    Ok(changes)
}

pub(crate) async fn fetch_stock_types(locale: &str) -> Result<Vec<StockType>> {
    let client = build_client()?;
    let (body, _): (PaginatedResponseDTO<StockTypeDTO>, _) = client
        .page(
            "/v3/reference/tickers/types",
            &[("asset_class", "stocks"), ("locale", locale)],
            PathRule::Exact,
            None,
        )
        .await?;
    if body.next_url.is_some() {
        return Err(invalid_page("next_url"));
    }
    page_rows(body.results, body.results_count, body.count)?
        .into_iter()
        .map(stock_type_to_canonical)
        .collect()
}
