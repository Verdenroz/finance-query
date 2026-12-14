//! Resumable minute and daily stock-bar pages.

use crate::adapters::massive::client::PathRule;
use crate::adapters::massive::models::{AggBarDTO, AggregateResponseDTO};
use crate::adapters::massive::{build_client, invalid_page};
use finance_query_base::init;
use finance_query_base::{
    PageCursor, PageMetadata, Provider, ProviderPage, Result, StockBar, StockBarsRequest,
};

pub(crate) fn bar_to_canonical(row: AggBarDTO) -> Result<StockBar> {
    if chrono::DateTime::from_timestamp_millis(row.timestamp).is_none()
        || [row.open, row.high, row.low, row.close, row.volume]
            .iter()
            .any(|v| !v.is_finite())
        || row.volume < 0.0
        || row.vwap.is_some_and(|v| !v.is_finite())
    {
        return Err(invalid_page("bar"));
    }
    Ok(init!(StockBar {
        timestamp: row.timestamp.div_euclid(1000),
        open: row.open,
        high: row.high,
        low: row.low,
        close: row.close,
        volume: row.volume,
        transactions: row.transactions,
        vwap: row.vwap,
    }))
}

pub(crate) async fn fetch_stock_bars_page(
    request: &StockBarsRequest,
    cursor: Option<&PageCursor>,
) -> Result<ProviderPage<StockBar>> {
    let client = build_client()?;
    let adjusted = request.split_adjusted();
    let adjustment = adjusted.to_string();
    let limit = request.page_size().to_string();
    let (_, timespan) = super::interval_to_massive(request.interval())?;
    let params = [
        ("adjusted", adjustment.as_str()),
        ("sort", request.sort_param()),
        ("limit", limit.as_str()),
    ];
    let path = format!(
        "/v2/aggs/ticker/{}/range/1/{}/{}/{}",
        finance_query_base::support::common::encode_path_segment(request.symbol()),
        timespan.as_str(),
        request.from(),
        request.to()
    );
    let (body, current): (AggregateResponseDTO, _) = client
        .page(&path, &params, PathRule::AggregateWindow, cursor)
        .await?;
    if body
        .ticker
        .as_ref()
        .is_some_and(|symbol| !symbol.eq_ignore_ascii_case(request.symbol()))
        || body.adjusted.is_some_and(|value| value != adjusted)
    {
        return Err(invalid_page("ticker/adjusted"));
    }
    let rows = match body.results {
        Some(rows) => rows,
        None if body.results_count == Some(0) => Vec::new(),
        None => return Err(invalid_page("results")),
    };
    if body.results_count.is_some_and(|count| count != rows.len()) {
        return Err(invalid_page("resultsCount"));
    }
    let items = rows
        .into_iter()
        .map(bar_to_canonical)
        .collect::<Result<Vec<_>>>()?;
    let next = client.continuation(
        body.next_url,
        &path,
        &params,
        PathRule::AggregateWindow,
        &current,
    )?;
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
