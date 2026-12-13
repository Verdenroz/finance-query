# Screeners

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: finance::screener](https://docs.rs/finance-query/latest/finance_query/finance/fn.screener.html)

The screener API lets you filter stocks and mutual funds by more than 80 typed fields. FinanceQuery supports both Yahoo Finance's predefined screeners and a typed custom screener query builder with a boolean filter tree, typed fields and typed results.

## Choosing a screener API

Three APIs screen the market, and they answer different questions.

| API | Use it for | Entry point |
|---|---|---|
| Predefined screeners | Yahoo's curated lists such as day gainers or most actives, with no filters of your own | `finance::screener(Screener, &ScreenerOptions)` |
| Custom screener | Your own conditions over typed Yahoo fields, with sorting, extra columns and paging | `finance::custom_screener(&ScreenerQuery)` |
| Routed screen | A basic market cap, price, beta, volume and sector screen that any provider with the `Discovery` capability can answer, such as FMP | `providers.discovery().screener(&ScreenCriteria)` |

The routed screen returns a `ScreenResults` with `rows` of `ScreenMatch` values in a provider-neutral shape, the `offset` of the page and a `total` that is `None` when the provider reports none. FMP reports no total, and the routed screen has no input offset. `ScreenCriteria::sector` takes a `Sector`. Its industry and exchange filters stay strings because each provider spells them differently.

## Predefined screeners

Yahoo Finance maintains a set of curated screeners. Pass a `Screener` variant and a `ScreenerOptions` to `finance::screener`. `ScreenerOptions` takes a `count` (default 25, at most 250) and an `offset`, the index of the first result. `count` returns a `Result`, and a count above 250 is an `InvalidParameter` error:

```rust no_run covers=finance_query::Screener
use finance_query::{Screener, ScreenerOptions, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Top 25 day gainers
    let gainers = finance::screener(Screener::DayGainers, &ScreenerOptions::new().count(25)?).await?;

    // Most actively traded stocks
    let actives = finance::screener(Screener::MostActives, &ScreenerOptions::new().count(50)?).await?;
    println!("Most actives returned: {}", actives.quotes.len());

    // Process results
    for quote in &gainers.quotes {
        let change_pct = quote.regular_market_change_percent.raw.unwrap_or(0.0);
        println!("{}: {:+.2}%", quote.symbol, change_pct);
    }
    Ok(())
}
```

`ScreenerResults` carries the `screener` that was requested, serialized as `"type"` in its kebab-case name such as `most-actives`, and `total`, the number of matches across all pages. Yahoo ignores a region for these screeners, so `ScreenerOptions` has no region. The REST endpoint `GET /v2/screeners/{screener}` takes `count` and `offset`, and the GraphQL query `screener(screener: ..., count: ..., offset: ...)` and the MCP `screener` tool take the same.

Screener responses are large but cheap to decode. CI checks this claim against real measurements:

<!-- soothfast:claim finance_query::de_screener.perfcnt.instructions < 5400000 -->
- Deserializing a real full screener response page (measured in
  `benches/soothfast.rs`) costs fewer than 5.4 million
  CPU instructions, so the network round trip dominates the call.

Available `Screener` variants:

<!-- soothfast:bind finance_query::Screener -->

| Variant | Description |
|---------|-------------|
| `DayGainers` | Top gaining stocks by % change |
| `DayLosers` | Top losing stocks by % change |
| `MostActives` | Highest trading volume stocks |
| `AggressiveSmallCaps` | High-risk small-cap stocks |
| `ConservativeForeignFunds` | Conservative international funds |
| `GrowthTechnologyStocks` | High-growth technology companies |
| `HighYieldBond` | High-yield bond funds |
| `MostShortedStocks` | Most heavily shorted stocks |
| `PortfolioAnchors` | Large blend core funds (4-5 star) |
| `SmallCapGainers` | Top small-cap gainers |
| `SolidLargeGrowthFunds` | Large-cap growth mutual funds (4-5 star) |
| `SolidMidcapGrowthFunds` | Mid-cap growth mutual funds (4-5 star) |
| `TopMutualFunds` | Top performing mutual funds by % change |
| `UndervaluedGrowthStocks` | Undervalued growth opportunities |
| `UndervaluedLargeCaps` | Undervalued large-cap companies |

<!-- /soothfast:bind -->

## Custom screeners

A custom screener is a `ScreenerQuery` over a typed field set: `EquityScreenerQuery` with `EquityField` for stocks, `FundScreenerQuery` with `FundField` for mutual funds. Numeric fields are enum variants with comparison methods, categorical fields (region, sector, industry, exchange, peer group, fund category) are typed values, and conditions combine with `.and()` / `.or()` into a tree. A field from the wrong set or a value of the wrong type is a compile error. An empty `all`, `any` or `any_of`, a non-finite operand and a `between` whose high bound is below its low bound are rejected with `InvalidParameter` when the query runs, as is a query Yahoo rejects.

| Type | Role |
|---|---|
| `EquityScreenerQuery` / `FundScreenerQuery` | Query for stocks / mutual funds |
| `EquityField` / `FundField` | Numeric fields (filters, sorting, columns) |
| `EquityRegion`, `EquitySector`, `EquityIndustry`, `EquityExchange`, `EquityPeerGroup` | Categorical equity fields, matched with `is` / `any_of` |
| `FundCategory`, `FundExchange` | Categorical fund fields |
| `ScreenerFilter` | The boolean filter tree |
| `CustomScreenerResults` | One page of `ScreenerRow`s |

### Basic example

```rust no_run covers=finance_query::EquityField
use finance_query::{
    EquityField, EquityRegion, EquityScreenerQuery, Region, SortOrder, finance,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let query = EquityScreenerQuery::new()
        .count(25)?
        .sort_by(EquityField::MarketCap, SortOrder::Descending)
        .filter(EquityRegion.is(Region::UnitedStates))
        .filter(EquityField::AvgVolume3M.gt(500_000.0))
        .filter(EquityField::MarketCap.gt(10_000_000_000.0))
        .filter(EquityField::PeRatio.between(10.0, 25.0))
        .columns([EquityField::ReturnOnEquity]);

    let page = finance::custom_screener(&query).await?;
    for row in &page.rows {
        println!(
            "{}: ROE {:?}",
            row.quote().symbol,
            row.get(EquityField::ReturnOnEquity)
        );
    }
    println!("{:?} matches in total", page.total);
    Ok(())
}
```

Repeated `.filter` calls combine with AND. `.count` returns a `Result` because a count above 250 is invalid. Each row carries the usual `row.quote()` plus the requested `columns` in `row.values()`, read with `row.get(field)` or `row.formatted(field)`.

Rows also carry the categorical values Yahoo reports. `row.category(EquitySector)` returns an `Option<Sector>`, and the same call works for `EquityRegion`, `EquityIndustry`, `EquityExchange`, `EquityPeerGroup`, `FundCategory` and `FundExchange`. `row.category_str(EquitySector)` returns the string Yahoo sent, for a value the library has no variant for. `row.categories()` lists them all by wire name.

### Conditions

Numeric fields take `gt`, `gte`, `lt`, `lte`, `eq` and `between`. Percent fields are percent points, so `ForwardDividendYield.gt(3.0)` means a yield above 3%. Screener filter and result fields are percent points, while the ratio fields of `Quote` are fractions, so a `ScreenerQuote` dividend yield of `0.003` is 0.3% and a `ChangePercent` of `1.5` is +1.5%.

```rust capture-output
use finance_query::{EquityField, EquityScreenerQuery, ScreenerFilter};

let value_stock = EquityField::PeRatio.lt(15.0).and(EquityField::PriceToBook.lt(2.0));
let income_stock = EquityField::ForwardDividendYield.gt(3.0);
let filter = ScreenerFilter::any([value_stock, income_stock]);

let query = EquityScreenerQuery::new().filter(filter);
println!("{}", serde_json::to_string(&query.get_filter()).unwrap());
```

```text soothfast-output
```

Categorical fields are unit structs. Their values are the library enums, so a sector cannot be passed where a region is expected.

```rust capture-output
use finance_query::{EquityRegion, EquitySector, Region, Sector};

let us_or_canada = EquityRegion.any_of([Region::UnitedStates, Region::Canada]);
let tech = EquitySector.is(Sector::Technology);
println!("{}", serde_json::to_string(&us_or_canada.and(tech)).unwrap());
```

```text soothfast-output
```

### Quote types

`ScreenerQuoteType` is `Equity` or `MutualFund`, spelled `equity` and `mutualfund` on the wire. The `Fund*` types, `FundScreenerQuery`, `FundField`, `FundCategory` and `FundExchange`, screen mutual funds.

### Pages

A `count` above 250 is an `InvalidParameter` error. `CustomScreenerResults` reports `total` across all pages as an `Option`, `None` when Yahoo sends none. Without a `total`, `page_after` keeps returning the next page until one comes back empty. `page_after` builds the query for the next page.

```rust no_run
use finance_query::{EquityField, EquityScreenerQuery, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut query = EquityScreenerQuery::new()
        .count(100)?
        .filter(EquityField::MarketCap.gt(1_000_000_000.0));
    loop {
        let page = finance::custom_screener(&query).await?;
        println!("{} rows from offset {}", page.rows.len(), page.offset);
        match query.page_after(&page) {
            Some(next) => query = next,
            None => break,
        }
    }
    Ok(())
}
```

### Preset constructors

```rust no_run
use finance_query::{EquityScreenerQuery, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let page = finance::custom_screener(&EquityScreenerQuery::most_shorted()).await?;
    println!("{} rows", page.rows.len());

    let _ = EquityScreenerQuery::high_dividend();
    let _ = EquityScreenerQuery::large_cap_growth();
    Ok(())
}
```

### Mutual fund screener

```rust no_run covers=finance_query::FundField
use finance_query::{FundField, FundScreenerQuery, SortOrder, finance};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let query = FundScreenerQuery::new()
        .count(10)?
        .sort_by(FundField::PerformanceRating, SortOrder::Descending)
        .filter(FundField::RiskRating.lte(3.0))
        .columns([FundField::PerformanceRating, FundField::RiskRating]);

    let page = finance::custom_screener(&query).await?;
    for row in &page.rows {
        println!("{}: {:?}", row.quote().symbol, row.get(FundField::RiskRating));
    }
    Ok(())
}
```

### Discovering fields

`ScreenerFieldInfo::all` lists every field a screener accepts with its unit, operators and, for categorical fields, the allowed values. The server serves the same listing at `GET /v2/screeners/fields?quoteType=equity|mutualfund` and as the GraphQL query `screenerFields`.

```rust capture-output
use finance_query::{ScreenerFieldInfo, ScreenerQuoteType};

let fields = ScreenerFieldInfo::all(ScreenerQuoteType::Equity);
assert!(fields.iter().any(|f| f.name == "returnOnEquity"));
println!("{}", fields.len());
```

```text soothfast-output
```

### Migrating from 3.x

The 3.x builder took Yahoo key strings and untyped conditions.

```rust ignore
// 3.x
let query = EquityScreenerQuery::new()
    .sort_by(EquityField::IntradayMarketCap, false)
    .add_condition(EquityField::Region.eq_str("us"))
    .add_condition(EquityField::AvgDailyVol3M.gt(500_000.0));

// 4.0
let query = EquityScreenerQuery::new()
    .sort_by(EquityField::MarketCap, SortOrder::Descending)
    .filter(EquityRegion.is(Region::UnitedStates))
    .filter(EquityField::AvgVolume3M.gt(500_000.0));
```

The rest of the screener API changed with it:

- `finance::screener(screener, count)` is `finance::screener(screener, &ScreenerOptions)`, and `ScreenerResults::screener_type` is `ScreenerResults::screener`, a `Screener`.
- `ScreenerQuery` fields are private. Read them with `get_count`, `get_offset`, `get_sort_field`, `get_sort_order`, `get_columns` and `get_filter`. `count` returns a `Result`.
- `ScreenerRow` fields are private. Use `quote()`, `values()`, `categories()` and the typed `category(EquitySector)`.
- `Screener::parse` and `Screener::valid_types` are gone. Use `str::parse` and `Screener::all`.
- `ScreenerFilters` and `ScreenerMatch`, the routed screen types, are `ScreenCriteria` and `ScreenMatch`, and `ScreenCriteria::sector` takes a `Sector`.
- The `fund` and `funds` spellings of `ScreenerQuoteType::MutualFund` are gone. Use `mutualfund`.
- The MCP `screener` tool and the GraphQL `screener` query name the screener `screener`, not `screener_type` or `type`.

`POST /v2/screeners/custom` takes the same tree:

```json
{"quoteType": "equity", "size": 25,
 "sort": {"field": "marketCap", "order": "desc"},
 "filter": {"and": [
   {"field": "region", "op": "is", "value": "us"},
   {"field": "avgVolume3m", "op": "gt", "value": 500000}]}}
```

Several categorical values changed with 4.0 because Yahoo matches industries, peer groups and fund categories by its own strings, and the old ones matched nothing. Industry values use the dash Yahoo reports, so `Industry::BanksDiversified` is now `"Banks—Diversified"` (an em dash, no spaces) instead of `"Banks - Diversified"`, in `screener_value()` and everywhere else a value is sent. These variants were removed because Yahoo has no such industry, and their slugs no longer resolve on the industry endpoints: `Coal`, `ForestProducts`, `ChemicalManufacturing`, `ManufacturingDiversified`, `MarinePortsAndServices`, `DataAnalytics`, `HardwareAndSoftwareDistribution`, `ClosedEndFundDebt`, `ClosedEndFundEquity`, `ClosedEndFundForeign` and `ExchangeTradedFund`. `CokingCoal`, `RecreationalVehicles`, `PackagingAndContainers`, `FinancialConglomerates`, `EducationAndTrainingServices`, `AdvertisingAgencies`, `AirportsAndAirServices` and `Airlines` were added because Yahoo lists them.

`ScreenerFundCategory` lost every `Eaa*` variant, `UsAllocation15To30Equity` to `UsAllocation85PlusEquity`, `UsTargetDate2060` and the variants Yahoo has no category for. `UsDiversifiedEmergingMarkets` now sends `"US Fund Diversified Emerging Mkts"`. Yahoo's plain category names that match funds gained variants without the `Us` prefix (`WorldStock`, `JapanStock`, `MarketNeutral`, `MuniOhio`, ...); the ones that match no funds stay out. `ScreenerPeerGroup` kept 17 variants and gained 25 (`Machinery`, `Healthcare`, `Utilities`, ...); the 69 it lost matched nothing. It also gained the 37 fund peer groups that match equity-screen rows (`UsFundLargeBlend`, `EaaFundChinaEquity`, `GlobalEquityLargeCap`, ...).

The response nests each match as `rows[].quote` with the requested `columns` under `rows[].values`. Yahoo key strings such as `intradaymarketcap` are rejected with a 400 that points at the field listing.

### DataFrames

With the `dataframe` feature, `CustomScreenerResults::to_dataframe` returns the quote columns, then one `f64` column per requested field and one string column per categorical field. Value and category columns are snake_case, so `returnOnEquity` becomes `return_on_equity` and `peerGroup` becomes `peer_group`. A requested field replaces a quote column of the same name, such as `market_cap`, and a category column named like a quote column, such as `exchange`, is left to the quote column.

## REST, GraphQL and MCP

The server exposes the same query as JSON. Every transport validates it through the library, so a wrong field, operator or value is a 400 that names the offending part and points at the field listing.

| Surface | Custom query | Field listing |
|---|---|---|
| REST | `POST /v2/screeners/custom` | `GET /v2/screeners/fields?quoteType=equity\|mutualfund` |
| GraphQL | `customScreener(input: ...)` | `screenerFields(quoteType: ...)` |
| MCP | `custom_screener` tool | `screener_fields` tool |

```json
{
  "quoteType": "equity",
  "size": 25,
  "offset": 0,
  "sort": {"field": "marketCap", "order": "desc"},
  "columns": ["returnOnEquity"],
  "filter": {"and": [
    {"field": "region", "op": "is", "value": "US"},
    {"or": [
      {"field": "peRatio", "op": "between", "value": [10, 25]},
      {"field": "forwardDividendYield", "op": "gt", "value": 3}
    ]}
  ]},
  "format": "raw",
  "fields": "rows,total"
}
```

Numeric leaves take `gt`, `gte`, `lt`, `lte`, `eq` and `between`; categorical leaves take `is` with one value or `anyOf` with an array. `filter` is optional and defaults to match-all. Results come back as `rows[].quote`, `rows[].values` and `rows[].categories`, with `total`, `offset`, `size`, and `skipped`. Equal queries share one cache entry on the server.

The GraphQL input takes `quoteType` as the enum `GqlScreenerQuoteType` (`equity`, `mutualfund`), `columns` as strings, `sort` as `{field, order}` with `order` as the enum `GqlSortOrder` (`asc`, `desc`), and the `filter` tree as JSON. Paging is offset based: send `offset` and read `total`.

`sort` takes `field` and `order`, each optional; an `order` without a `field` applies to the default sort field (market cap for equities, price for funds). Any other key, or a `sort` that is not an object, is a 400. On REST and MCP, categorical values, `quoteType` and `order` match in any case, and a value parses in the spelling a row reports in `rows[].categories` (`US`, `Technology`, `Banks—Regional`) as well as the canonical one listed by the field listing. Without a `filter` the query matches every priced record, so records without a value for the sort field still appear.

## Field reference

Percent fields are percent points.

### `EquityField`

<!-- soothfast:bind finance_query::EquityField -->

| Variant | Name | Unit | Description |
|---|---|---|---|
| `Price` | `price` | currency | Last traded price. |
| `ClosePrice` | `closePrice` | currency | Price at the previous close. |
| `Change` | `change` | currency | Price change since the previous close. |
| `ChangePercent` | `changePercent` | percent | Price change since the previous close, in percent. |
| `FiftyTwoWeekHigh` | `fiftyTwoWeekHigh` | currency | 52-week high, measured at the last close. |
| `FiftyTwoWeekLow` | `fiftyTwoWeekLow` | currency | 52-week low, measured at the last close. |
| `FiftyTwoWeekChangePercent` | `fiftyTwoWeekChangePercent` | percent | Price change over the past 52 weeks, in percent. |
| `MarketCap` | `marketCap` | currency | Market capitalization at the latest price. |
| `MarketCapAtClose` | `marketCapAtClose` | currency | Market capitalization at the last close. |
| `Beta` | `beta` | ratio | Beta against the market. |
| `AvgVolume3M` | `avgVolume3m` | count | Average daily volume over three months. |
| `InsiderOwnershipPercent` | `insiderOwnershipPercent` | percent | Share of shares held by insiders, in percent. |
| `InstitutionalOwnershipPercent` | `institutionalOwnershipPercent` | percent | Share of shares held by institutions, in percent. |
| `Volume` | `volume` | count | Volume traded in the current session. |
| `CloseVolume` | `closeVolume` | count | Volume traded in the previous session. |
| `ShortPercentOfSharesOutstanding` | `shortPercentOfSharesOutstanding` | percent | Short interest as a share of shares outstanding, in percent. |
| `ShortInterest` | `shortInterest` | count | Shares sold short. |
| `ShortPercentOfFloat` | `shortPercentOfFloat` | percent | Short interest as a share of the float, in percent. |
| `DaysToCover` | `daysToCover` | ratio | Short interest divided by average daily volume. |
| `ShortInterestChangePercent` | `shortInterestChangePercent` | percent | Change in short interest since the prior report, in percent. |
| `BookValuePerShare` | `bookValuePerShare` | currency | Book value per share, trailing twelve months. |
| `PriceToSales` | `priceToSales` | ratio | Market capitalization at close over trailing twelve month revenue. |
| `EvToRevenue` | `evToRevenue` | ratio | Enterprise value at close over trailing twelve month revenue. |
| `PriceToBook` | `priceToBook` | ratio | Price over book value per share, latest quarter. |
| `PeRatio` | `peRatio` | ratio | Price over trailing twelve month earnings, at the latest price. |
| `PriceToTangibleBook` | `priceToTangibleBook` | ratio | Price at close over tangible book value per share. |
| `PegRatio5Y` | `pegRatio5y` | ratio | Price/earnings to growth over five years. |
| `ConsecutiveDividendGrowthYears` | `consecutiveDividendGrowthYears` | count | Consecutive years of dividend growth. |
| `ReturnOnAssets` | `returnOnAssets` | percent | Net income over total assets, trailing twelve months, in percent. |
| `ReturnOnEquity` | `returnOnEquity` | percent | Net income over shareholder equity, trailing twelve months, in percent. |
| `ForwardDividendPerShare` | `forwardDividendPerShare` | currency | Annualized forward dividend per share. |
| `ForwardDividendYield` | `forwardDividendYield` | percent | Forward dividend over price, in percent. |
| `ReturnOnTotalCapital` | `returnOnTotalCapital` | percent | Return on total capital, trailing twelve months, in percent. |
| `EvToEbit` | `evToEbit` | ratio | Enterprise value at close over trailing twelve month EBIT. |
| `NetDebtToEbitda` | `netDebtToEbitda` | ratio | Net debt over trailing twelve month EBITDA. |
| `TotalDebtToEquity` | `totalDebtToEquity` | percent | Total debt over total equity, in percent. |
| `LongTermDebtToEquity` | `longTermDebtToEquity` | percent | Long-term debt over total equity, in percent. |
| `EbitToInterestExpense` | `ebitToInterestExpense` | ratio | EBIT over interest expense, trailing twelve months. |
| `EbitdaToInterestExpense` | `ebitdaToInterestExpense` | ratio | EBITDA over interest expense, trailing twelve months. |
| `EvToEbitda` | `evToEbitda` | ratio | Enterprise value at close over trailing twelve month EBITDA. |
| `TotalDebtToEbitda` | `totalDebtToEbitda` | ratio | Total debt over trailing twelve month EBITDA. |
| `QuickRatio` | `quickRatio` | ratio | Quick assets over current liabilities. |
| `AltmanZScore` | `altmanZScore` | score | Altman Z-score, a bankruptcy-risk measure. |
| `CurrentRatio` | `currentRatio` | ratio | Current assets over current liabilities. |
| `OperatingCashFlowToCurrentLiabilities` | `operatingCashFlowToCurrentLiabilities` | ratio | Operating cash flow over current liabilities. |
| `TotalRevenue` | `totalRevenue` | currency | Total revenue, trailing twelve months. |
| `NetIncomeMargin` | `netIncomeMargin` | percent | Net income over revenue, trailing twelve months, in percent. |
| `GrossProfit` | `grossProfit` | currency | Gross profit, trailing twelve months. |
| `EbitdaGrowth1Y` | `ebitdaGrowth1y` | percent | One-year EBITDA growth, in percent. |
| `EpsDilutedContinuingOps` | `epsDilutedContinuingOps` | currency | Diluted EPS from continuing operations, trailing twelve months. |
| `QuarterlyRevenueGrowth` | `quarterlyRevenueGrowth` | percent | Revenue growth against the same quarter a year earlier, in percent. |
| `EpsGrowth` | `epsGrowth` | percent | EPS growth, trailing twelve months, in percent. |
| `NetIncome` | `netIncome` | currency | Net income, trailing twelve months. |
| `Ebitda` | `ebitda` | currency | EBITDA, trailing twelve months. |
| `EpsDilutedGrowth1Y` | `epsDilutedGrowth1y` | percent | One-year diluted EPS growth, in percent. |
| `RevenueGrowth1Y` | `revenueGrowth1y` | percent | One-year revenue growth, in percent. |
| `OperatingIncome` | `operatingIncome` | currency | Operating income, trailing twelve months. |
| `NetIncomeGrowth1Y` | `netIncomeGrowth1y` | percent | One-year net income growth, in percent. |
| `GrossProfitMargin` | `grossProfitMargin` | percent | Gross profit over revenue, trailing twelve months, in percent. |
| `EbitdaMargin` | `ebitdaMargin` | percent | EBITDA over revenue, trailing twelve months, in percent. |
| `Ebit` | `ebit` | currency | EBIT, trailing twelve months. |
| `EpsBasicContinuingOps` | `epsBasicContinuingOps` | currency | Basic EPS from continuing operations, trailing twelve months. |
| `EpsBasic` | `epsBasic` | currency | Basic EPS, trailing twelve months. |
| `EpsDiluted` | `epsDiluted` | currency | Diluted EPS, trailing twelve months. |
| `TotalAssets` | `totalAssets` | currency | Total assets, latest reported. |
| `CommonSharesOutstanding` | `commonSharesOutstanding` | count | Common shares outstanding, latest reported. |
| `TotalDebt` | `totalDebt` | currency | Total debt, latest reported. |
| `TotalEquity` | `totalEquity` | currency | Total equity, latest reported. |
| `TotalCurrentAssets` | `totalCurrentAssets` | currency | Total current assets, latest reported. |
| `CashAndShortTermInvestments` | `cashAndShortTermInvestments` | currency | Cash and short-term investments, latest reported. |
| `CommonEquity` | `commonEquity` | currency | Common equity, latest reported. |
| `TotalCurrentLiabilities` | `totalCurrentLiabilities` | currency | Total current liabilities, latest reported. |
| `SharesOutstanding` | `sharesOutstanding` | count | Total shares outstanding. |
| `LeveredFreeCashFlow` | `leveredFreeCashFlow` | currency | Levered free cash flow, trailing twelve months. |
| `CapitalExpenditure` | `capitalExpenditure` | currency | Capital expenditure, trailing twelve months. |
| `CashFromOperations` | `cashFromOperations` | currency | Cash from operations, trailing twelve months. |
| `LeveredFreeCashFlowGrowth1Y` | `leveredFreeCashFlowGrowth1y` | percent | One-year levered free cash flow growth, in percent. |
| `UnleveredFreeCashFlow` | `unleveredFreeCashFlow` | currency | Unlevered free cash flow, trailing twelve months. |
| `CashFromOperationsGrowth1Y` | `cashFromOperationsGrowth1y` | percent | One-year cash from operations growth, in percent. |
| `EsgScore` | `esgScore` | score | Overall ESG score. |
| `EnvironmentalScore` | `environmentalScore` | score | Environmental pillar score. |
| `GovernanceScore` | `governanceScore` | score | Governance pillar score. |
| `SocialScore` | `socialScore` | score | Social pillar score. |
| `HighestControversy` | `highestControversy` | score | Highest ESG controversy level. |

<!-- /soothfast:bind -->

### `FundField`

<!-- soothfast:bind finance_query::FundField -->

| Variant | Name | Unit | Description |
|---|---|---|---|
| `Price` | `price` | currency | Last traded price. |
| `ClosePrice` | `closePrice` | currency | Price at the previous close. |
| `Change` | `change` | currency | Price change since the previous close. |
| `PerformanceRating` | `performanceRating` | score | Overall performance rating. |
| `RiskRating` | `riskRating` | score | Overall risk rating. |
| `MinInitialInvestment` | `minInitialInvestment` | currency | Minimum initial investment. |
| `AnnualReturnCategoryRank1Y` | `annualReturnCategoryRank1y` | count | One-year return rank within the fund category. |

<!-- /soothfast:bind -->

## Next steps

- [Finance Module](finance.md) - All market-wide functions including `screener()` and `custom_screener()`
- [Ticker API](ticker.md) - Detailed data for individual symbols returned by a screener
- [Batch Tickers](tickers.md) - Fetch quotes, charts, and indicators for screener results in bulk
