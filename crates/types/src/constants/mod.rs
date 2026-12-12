/// Typed exchange codes for screener queries.
///
/// Use with `EquityExchange` or `FundExchange`.
///
/// For mutual fund queries use [`ExchangeCode::Nas`](exchange_codes::ExchangeCode::Nas).
///
/// # Example
///
/// ```
/// use finance_query::{EquityExchange, EquityScreenerQuery, ExchangeCode};
///
/// let query = EquityScreenerQuery::new().filter(EquityExchange.is(ExchangeCode::Nms));
/// ```
pub mod exchange_codes;

/// Fundamental timeseries field types for financial statements
///
/// Metric names as they key `FinancialStatement::statement` for Yahoo-sourced
/// statements, without a frequency prefix: `TOTAL_REVENUE` is `"TotalRevenue"`.
/// Fetching adds the `"annual"`/`"quarterly"` prefix on the wire
/// (`Frequency::prefix`) and strips it again when parsing. Other providers keep
/// their own metric names (e.g. `"revenue"`).
pub mod fundamental_types;

/// World market indices
pub mod indices;

/// Typed industry identifiers shared between the industry endpoint and screener queries.
///
/// Use with `finance::industry()` for the data endpoint, and with
/// `EquityIndustry` for screener filtering.
///
/// - `as_slug()` → lowercase hyphenated key for `finance::industry()` (e.g. `"semiconductors"`)
/// - `From<Industry> for String` → screener display name (e.g. `"Semiconductors"`)
///
/// # Example
///
/// ```no_run
/// use finance_query::{finance, EquityIndustry, EquityScreenerQuery, Industry};
///
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// // Industry endpoint
/// let data = finance::industry(Industry::Semiconductors).await?;
///
/// // Screener filter
/// let query = EquityScreenerQuery::new().filter(EquityIndustry.is(Industry::Semiconductors));
/// # Ok(())
/// # }
/// ```
pub mod industries;

/// Predefined screener selectors for Yahoo Finance
pub mod screeners;

/// Yahoo Finance sector types
///
/// These are the 11 GICS sectors available on Yahoo Finance.
pub mod sectors;

mod enums;

pub use enums::{
    FiscalQuarter, Frequency, Interval, Region, StatementType, TimeRange, ValueFormat,
};
