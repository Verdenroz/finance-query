//! Yahoo's custom screener request body and the keys it names fields by.

use finance_query_base::error::{FinanceError, Result};
use finance_query_base::models::discovery::screeners::{
    EquityCategoryCondition, EquityField, FundCategoryCondition, FundField, ScreenerCategory,
    ScreenerComparison, ScreenerField, ScreenerFilter, ScreenerFundCategory, ScreenerQuery,
    SortOrder,
};
use serde::Serialize;
use serde_json::Value;

/// A screener field with Yahoo request and response keys.
#[doc(hidden)]
pub trait WireField: ScreenerField {
    /// The `quoteType` Yahoo names this screener by.
    const WIRE_QUOTE_TYPE: &'static str;

    /// Columns every query requests so rows can be mapped into quotes.
    const BASE_COLUMNS: &'static [&'static str];

    /// Categorical values a row reports, as (wire name, response key).
    const CATEGORY_KEYS: &'static [(&'static str, &'static str)];

    /// Request key and response key, or `None` for a field the table does not cover.
    ///
    /// A test over `all()` keeps every current field covered.
    fn keys(self) -> Option<(&'static str, &'static str)>;

    /// Yahoo request key and values of a categorical condition.
    fn category(condition: &Self::Category) -> Result<(&'static str, Vec<String>)>;
}

macro_rules! wire_keys {
    ($field:ty; $( $variant:ident => $request:literal, $response:literal; )*) => {
        fn keys(self) -> Option<(&'static str, &'static str)> {
            match self {
                $( <$field>::$variant => Some(($request, $response)), )*
                _ => None,
            }
        }
    };
}

impl WireField for EquityField {
    const WIRE_QUOTE_TYPE: &'static str = "EQUITY";

    const BASE_COLUMNS: &'static [&'static str] = &[
        "ticker",
        "companyshortname",
        "intradayprice",
        "intradaypricechange",
        "percentchange",
        "intradaymarketcap",
        "dayvolume",
        "avgdailyvol3m",
        "peratio.lasttwelvemonths",
        "fiftytwowkpercentchange",
        "exchange",
        "sector",
        "region",
        "industry",
        "peer_group",
    ];

    const CATEGORY_KEYS: &'static [(&'static str, &'static str)] = &[
        ("sector", "sector"),
        ("region", "region"),
        ("industry", "industry"),
        ("exchange", "exchange"),
        ("peerGroup", "peerGroup"),
    ];

    wire_keys! { EquityField;
        ClosePrice => "eodprice", "eodPrice";
        Price => "intradayprice", "regularMarketPrice";
        Change => "intradaypricechange", "regularMarketChange";
        ChangePercent => "percentchange", "regularMarketChangePercent";
        FiftyTwoWeekHigh => "lastclose52weekhigh.lasttwelvemonths", "lastClose52WeekHighLtm";
        FiftyTwoWeekChangePercent => "fiftytwowkpercentchange", "fiftyTwoWeekChangePercent";
        FiftyTwoWeekLow => "lastclose52weeklow.lasttwelvemonths", "lastClose52WeekLowLtm";
        MarketCap => "intradaymarketcap", "marketCap";
        MarketCapAtClose => "lastclosemarketcap.lasttwelvemonths", "lastCloseMarketCapLtm";
        Beta => "beta", "beta";
        AvgVolume3M => "avgdailyvol3m", "avgDailyVol3m";
        InsiderOwnershipPercent => "pctheldinsider", "percentOfSharesOutHeldByInsider";
        InstitutionalOwnershipPercent => "pctheldinst", "percentOfSharesOutHeldByInstitutions";
        Volume => "dayvolume", "regularMarketVolume";
        CloseVolume => "eodvolume", "eodVolume";
        ShortPercentOfSharesOutstanding => "short_percentage_of_shares_outstanding.value", "shortPercentageOfSharesOutstanding";
        ShortInterest => "short_interest.value", "shortInterest";
        ShortPercentOfFloat => "short_percentage_of_float.value", "shortPercentageOfFloat";
        DaysToCover => "days_to_cover_short.value", "daysToCoverShort";
        ShortInterestChangePercent => "short_interest_percentage_change.value", "shortInterestPercentageChange";
        BookValuePerShare => "bookvalueshare.lasttwelvemonths", "bookValueShareLtm";
        PriceToSales => "lastclosemarketcaptotalrevenue.lasttwelvemonths", "priceSalesRatioLtm";
        EvToRevenue => "lastclosetevtotalrevenue.lasttwelvemonths", "lastCloseTevTotalRevenueLtm";
        PriceToBook => "pricebookratio.quarterly", "priceBookRatioQuarterly";
        PeRatio => "peratio.lasttwelvemonths", "peRatioLtm";
        PriceToTangibleBook => "lastclosepricetangiblebookvalue.lasttwelvemonths", "lastClosePriceTangibleBookValueLtm";
        PegRatio5Y => "pegratio_5y", "pegRatio5Yr";
        ConsecutiveDividendGrowthYears => "consecutive_years_of_dividend_growth_count", "consecutiveYearsOfDividendGrowthCount";
        ReturnOnAssets => "returnonassets.lasttwelvemonths", "returnOnAssetsPercentLtm";
        ReturnOnEquity => "returnonequity.lasttwelvemonths", "returnOnEquityPercentLtm";
        ForwardDividendPerShare => "forward_dividend_per_share", "forwardDividendPerShare";
        ForwardDividendYield => "forward_dividend_yield", "forwardDividendYieldPercent";
        ReturnOnTotalCapital => "returnontotalcapital.lasttwelvemonths", "returnOnTotalCapitalLtm";
        EvToEbit => "lastclosetevebit.lasttwelvemonths", "lastCloseTevEbitLtm";
        NetDebtToEbitda => "netdebtebitda.lasttwelvemonths", "netDebtEbitdaLtm";
        TotalDebtToEquity => "totaldebtequity.lasttwelvemonths", "totalDebtEquityPercentLtm";
        LongTermDebtToEquity => "ltdebtequity.lasttwelvemonths", "longTermDebtEquityPercentLtm";
        EbitToInterestExpense => "ebitinterestexpense.lasttwelvemonths", "ebitInterestExpenseLtm";
        EbitdaToInterestExpense => "ebitdainterestexpense.lasttwelvemonths", "ebitdaInterestExpenseLtm";
        EvToEbitda => "lastclosetevebitda.lasttwelvemonths", "lastCloseTevEbitdaLtm";
        TotalDebtToEbitda => "totaldebtebitda.lasttwelvemonths", "totalDebtEbitdaLtm";
        QuickRatio => "quickratio.lasttwelvemonths", "quickRatioLtm";
        AltmanZScore => "altmanzscoreusingtheaveragestockinformationforaperiod.lasttwelvemonths", "altmanZScoreLtm";
        CurrentRatio => "currentratio.lasttwelvemonths", "currentRatioLtm";
        OperatingCashFlowToCurrentLiabilities => "operatingcashflowtocurrentliabilities.lasttwelvemonths", "operatingCashFlowToCurrentLiabilitiesLtm";
        TotalRevenue => "totalrevenues.lasttwelvemonths", "totalRevenueLtm";
        NetIncomeMargin => "netincomemargin.lasttwelvemonths", "netIncomeMarginPercentLtm";
        GrossProfit => "grossprofit.lasttwelvemonths", "grossProfitLtm";
        EbitdaGrowth1Y => "ebitda1yrgrowth.lasttwelvemonths", "ebitda1YrGrowthPercentLtm";
        EpsDilutedContinuingOps => "dilutedepscontinuingoperations.lasttwelvemonths", "dilutedEpsContinuingOperationsLtm";
        QuarterlyRevenueGrowth => "quarterlyrevenuegrowth.quarterly", "revenueGrowthPercentYoYQuarterly";
        EpsGrowth => "epsgrowth.lasttwelvemonths", "epsGrowthPercentLtm";
        NetIncome => "netincomeis.lasttwelvemonths", "netIncomeIsLtm";
        Ebitda => "ebitda.lasttwelvemonths", "ebitdaLtm";
        EpsDilutedGrowth1Y => "dilutedeps1yrgrowth.lasttwelvemonths", "dilutedEps1YrGrowthPercentLtm";
        RevenueGrowth1Y => "totalrevenues1yrgrowth.lasttwelvemonths", "totalRevenue1YrGrowthPercentLtm";
        OperatingIncome => "operatingincome.lasttwelvemonths", "operatingIncomeLtm";
        NetIncomeGrowth1Y => "netincome1yrgrowth.lasttwelvemonths", "netIncome1YrGrowthPercentLtm";
        GrossProfitMargin => "grossprofitmargin.lasttwelvemonths", "grossProfitMarginPercentLtm";
        EbitdaMargin => "ebitdamargin.lasttwelvemonths", "ebitdaMarginPercentLtm";
        Ebit => "ebit.lasttwelvemonths", "ebitLtm";
        EpsBasicContinuingOps => "basicepscontinuingoperations.lasttwelvemonths", "basicEpsContinuingOperationsLtm";
        EpsBasic => "netepsbasic.lasttwelvemonths", "netEpsBasicLtm";
        EpsDiluted => "netepsdiluted.lasttwelvemonths", "netEpsDilutedLtm";
        TotalAssets => "totalassets.lasttwelvemonths", "totalAssetsLtm";
        CommonSharesOutstanding => "totalcommonsharesoutstanding.lasttwelvemonths", "totalCommonSharesOutstandingLtm";
        TotalDebt => "totaldebt.lasttwelvemonths", "totalDebtLtm";
        TotalEquity => "totalequity.lasttwelvemonths", "totalEquityLtm";
        TotalCurrentAssets => "totalcurrentassets.lasttwelvemonths", "totalCurrentAssetsLtm";
        CashAndShortTermInvestments => "totalcashandshortterminvestments.lasttwelvemonths", "totalCashAndShortTermInvestmentsLtm";
        CommonEquity => "totalcommonequity.lasttwelvemonths", "totalCommonEquityLtm";
        TotalCurrentLiabilities => "totalcurrentliabilities.lasttwelvemonths", "totalCurrentLiabilitiesLtm";
        SharesOutstanding => "totalsharesoutstanding", "totalSharesOutstanding";
        LeveredFreeCashFlow => "leveredfreecashflow.lasttwelvemonths", "leveredFreeCashFlowLtm";
        CapitalExpenditure => "capitalexpenditure.lasttwelvemonths", "capitalExpenditureLtm";
        CashFromOperations => "cashfromoperations.lasttwelvemonths", "cashFromOperationsLtm";
        LeveredFreeCashFlowGrowth1Y => "leveredfreecashflow1yrgrowth.lasttwelvemonths", "leveredFreeCashFlow1YrGrowthPercentLtm";
        UnleveredFreeCashFlow => "unleveredfreecashflow.lasttwelvemonths", "unleveredFreeCashFlowLtm";
        CashFromOperationsGrowth1Y => "cashfromoperations1yrgrowth.lasttwelvemonths", "cashFromOperations1YrGrowthPercentLtm";
        EsgScore => "esg_score", "esgScore";
        EnvironmentalScore => "environmental_score", "environmentalScore";
        GovernanceScore => "governance_score", "governanceScore";
        SocialScore => "social_score", "socialScore";
        HighestControversy => "highest_controversy", "highestControversy";
    }

    fn category(condition: &EquityCategoryCondition) -> Result<(&'static str, Vec<String>)> {
        match condition {
            EquityCategoryCondition::Region(v) => Ok((
                "region",
                v.iter().map(|r| r.region().to_ascii_lowercase()).collect(),
            )),
            EquityCategoryCondition::Sector(v) => Ok((
                "sector",
                v.iter().map(|s| s.display_name().to_string()).collect(),
            )),
            EquityCategoryCondition::Industry(v) => Ok((
                "industry",
                v.iter().map(|i| i.screener_value().to_string()).collect(),
            )),
            EquityCategoryCondition::Exchange(v) => Ok((
                "exchange",
                v.iter().map(|e| e.as_str().to_string()).collect(),
            )),
            EquityCategoryCondition::PeerGroup(v) => Ok((
                "peer_group",
                v.iter().map(|p| p.as_str().to_string()).collect(),
            )),
            _ => Err(unsupported(condition.field_name())),
        }
    }
}

/// The screener matches Morningstar's bare category name, without the region prefix of `as_str`.
fn fund_category_value(category: ScreenerFundCategory) -> String {
    let name = category.as_str();
    name.strip_prefix("US Fund ")
        .or_else(|| name.strip_prefix("EAA Fund "))
        .unwrap_or(name)
        .to_string()
}

impl WireField for FundField {
    const WIRE_QUOTE_TYPE: &'static str = "MUTUALFUND";

    const BASE_COLUMNS: &'static [&'static str] = &[
        "ticker",
        "companyshortname",
        "intradayprice",
        "intradaypricechange",
        "exchange",
        "categoryname",
    ];

    const CATEGORY_KEYS: &'static [(&'static str, &'static str)] = &[
        ("category", "morningstarCategoryName"),
        ("exchange", "exchange"),
    ];

    wire_keys! { FundField;
        ClosePrice => "eodprice", "eodPrice";
        Change => "intradaypricechange", "regularMarketChange";
        Price => "intradayprice", "regularMarketPrice";
        PerformanceRating => "performanceratingoverall", "performanceRatingOverall";
        MinInitialInvestment => "initialinvestment", "initialInvestment";
        AnnualReturnCategoryRank1Y => "annualreturnnavy1categoryrank", "annualReturnNavY1CategoryRank";
        RiskRating => "riskratingoverall", "riskRatingOverall";
    }

    fn category(condition: &FundCategoryCondition) -> Result<(&'static str, Vec<String>)> {
        match condition {
            FundCategoryCondition::Category(v) => Ok((
                "categoryname",
                v.iter().map(|c| fund_category_value(*c)).collect(),
            )),
            FundCategoryCondition::Exchange(v) => Ok((
                "exchange",
                v.iter().map(|e| e.as_str().to_string()).collect(),
            )),
            _ => Err(unsupported(condition.field_name())),
        }
    }
}

fn unsupported(field: &str) -> FinanceError {
    FinanceError::invalid_parameter(
        field.to_string(),
        "the Yahoo screener does not support this field",
    )
}

fn request_key<F: WireField>(field: F) -> Result<&'static str> {
    field
        .keys()
        .map(|(request, _)| request)
        .ok_or_else(|| unsupported(field.name()))
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Operand {
    Group(Group),
    Condition(Condition),
}

#[derive(Debug, Serialize)]
struct Group {
    operator: &'static str,
    operands: Vec<Operand>,
}

#[derive(Debug, Serialize)]
struct Condition {
    operator: &'static str,
    operands: Vec<Value>,
}

fn condition(operator: &'static str, key: &str, values: Vec<Value>) -> Operand {
    let operands = std::iter::once(Value::from(key)).chain(values).collect();
    Operand::Condition(Condition { operator, operands })
}

fn equals(key: &str, value: String) -> Operand {
    condition("eq", key, vec![value.into()])
}

/// The JSON body Yahoo's custom screener endpoint takes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireQuery {
    size: u32,
    offset: u32,
    sort_type: &'static str,
    sort_field: &'static str,
    include_fields: Vec<&'static str>,
    top_operator: &'static str,
    query: Group,
    quote_type: &'static str,
}

impl WireQuery {
    fn new<F: WireField>(sort_field: &'static str, operands: Vec<Operand>) -> Self {
        let operands = if operands.is_empty() {
            // Yahoo rejects an empty condition group; every priced record satisfies this one.
            vec![condition("gt", "intradayprice", vec![Value::from(-1e18)])]
        } else {
            operands
        };
        Self {
            size: 25,
            offset: 0,
            sort_type: "DESC",
            sort_field,
            include_fields: F::BASE_COLUMNS.to_vec(),
            top_operator: "and",
            query: Group {
                operator: "and",
                operands,
            },
            quote_type: F::WIRE_QUOTE_TYPE,
        }
    }

    /// An equity query sorted by market cap with free-form string conditions.
    ///
    /// Sector, industry and exchange arrive as plain strings from the routed provider
    /// filters, so they bypass the typed value enums.
    pub(crate) fn equity(
        strings: impl IntoIterator<Item = (&'static str, String)>,
        ranges: impl IntoIterator<Item = (EquityField, Option<f64>, Option<f64>)>,
        size: Option<u32>,
    ) -> Result<Self> {
        let mut operands: Vec<Operand> = strings
            .into_iter()
            .map(|(key, value)| equals(key, value))
            .collect();
        for (field, min, max) in ranges {
            let key = request_key(field)?;
            operands.extend(match (min, max) {
                (Some(min), Some(max)) => {
                    Some(condition("btwn", key, vec![min.into(), max.into()]))
                }
                (Some(min), None) => Some(condition("gte", key, vec![min.into()])),
                (None, Some(max)) => Some(condition("lte", key, vec![max.into()])),
                (None, None) => None,
            });
        }
        let query = Self::new::<EquityField>("intradaymarketcap", operands);
        if size.is_some_and(|n| n > ScreenerQuery::<EquityField>::MAX_COUNT) {
            return Err(FinanceError::invalid_parameter(
                "limit",
                format!(
                    "must be at most {}",
                    ScreenerQuery::<EquityField>::MAX_COUNT
                ),
            ));
        }
        Ok(Self {
            size: size.unwrap_or(query.size),
            ..query
        })
    }

    /// Translates a typed query, or fails when a field has no Yahoo key.
    pub(crate) fn from_query<F: WireField>(query: &ScreenerQuery<F>) -> Result<Self> {
        let sort_field = request_key(query.get_sort_field())?;
        let mut include_fields = F::BASE_COLUMNS.to_vec();
        for column in query.get_columns() {
            let key = request_key(*column)?;
            if !include_fields.contains(&key) {
                include_fields.push(key);
            }
        }
        let operands = match query.get_filter() {
            None => Vec::new(),
            Some(ScreenerFilter::And(children)) => nonempty("and", children)?
                .iter()
                .map(operand)
                .collect::<Result<_>>()?,
            Some(other) => vec![operand(other)?],
        };
        Ok(Self {
            size: query.get_count(),
            offset: query.get_offset(),
            sort_type: match query.get_sort_order() {
                SortOrder::Ascending => "ASC",
                _ => "DESC",
            },
            include_fields,
            ..Self::new::<F>(sort_field, operands)
        })
    }
}

fn invalid(param: &str, reason: &str) -> FinanceError {
    FinanceError::invalid_parameter(param.to_string(), reason.to_string())
}

fn nonempty<'a, F: WireField>(
    kind: &str,
    children: &'a [ScreenerFilter<F>],
) -> Result<&'a [ScreenerFilter<F>]> {
    if children.is_empty() {
        return Err(invalid(
            "filter",
            &format!("\"{kind}\" needs at least one condition"),
        ));
    }
    Ok(children)
}

fn finite(field: &str, value: f64) -> Result<f64> {
    if value.is_finite() {
        return Ok(value);
    }
    Err(invalid(field, "operands must be finite numbers"))
}

fn operand<F: WireField>(filter: &ScreenerFilter<F>) -> Result<Operand> {
    match filter {
        ScreenerFilter::And(children) => group("and", nonempty("and", children)?),
        ScreenerFilter::Or(children) => group("or", nonempty("or", children)?),
        ScreenerFilter::Compare { field, op, value } => {
            let operator = match op {
                ScreenerComparison::Gt => "gt",
                ScreenerComparison::Gte => "gte",
                ScreenerComparison::Lt => "lt",
                ScreenerComparison::Lte => "lte",
                _ => "eq",
            };
            Ok(condition(
                operator,
                request_key(*field)?,
                vec![finite(field.name(), *value)?.into()],
            ))
        }
        ScreenerFilter::Between { field, low, high } => {
            let (low, high) = (finite(field.name(), *low)?, finite(field.name(), *high)?);
            if high < low {
                return Err(invalid(field.name(), "\"between\" needs low <= high"));
            }
            Ok(condition(
                "btwn",
                request_key(*field)?,
                vec![low.into(), high.into()],
            ))
        }
        ScreenerFilter::Category(category) => {
            let (key, values) = F::category(category)?;
            let mut matches: Vec<Operand> = values.into_iter().map(|v| equals(key, v)).collect();
            match matches.len() {
                0 => Err(FinanceError::invalid_parameter(
                    key.to_string(),
                    "anyOf needs at least one value",
                )),
                1 => Ok(matches.remove(0)),
                _ => Ok(Operand::Group(Group {
                    operator: "or",
                    operands: matches,
                })),
            }
        }
        _ => Err(FinanceError::invalid_parameter(
            "filter",
            "unsupported filter node",
        )),
    }
}

fn group<F: WireField>(operator: &'static str, children: &[ScreenerFilter<F>]) -> Result<Operand> {
    Ok(Operand::Group(Group {
        operator,
        operands: children.iter().map(operand).collect::<Result<_>>()?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::models::discovery::screeners::{
        EquityFilter, EquityIndustry, EquityPeerGroup, EquityRegion, EquityScreenerQuery,
        EquitySector, FundCategory, FundScreenerQuery, ScreenerFilter, ScreenerFundCategory,
        ScreenerPeerGroup,
    };
    use finance_query_types::constants::sectors::Sector;
    use finance_query_types::constants::{Region, industries::Industry};
    use serde_json::json;

    fn live_values(key: &str) -> Vec<String> {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../../../../tests/fixtures/yahoo/screener_category_values.json"
        ))
        .unwrap();
        serde_json::from_value(fixture[key].clone()).unwrap()
    }

    fn equity_wire(filter: ScreenerFilter<EquityField>) -> String {
        let ScreenerFilter::Category(condition) = filter else {
            panic!("not a category filter")
        };
        EquityField::category(&condition).unwrap().1.remove(0)
    }

    #[test]
    fn every_industry_peer_group_and_fund_category_is_a_value_yahoo_lists() {
        let industries = live_values("industry");
        let industry_wires: Vec<_> = Industry::all()
            .iter()
            .map(|i| equity_wire(EquityIndustry.is(*i)))
            .collect();
        for wire in &industry_wires {
            assert!(industries.contains(wire), "{wire}");
        }
        let missing: Vec<_> = industries
            .iter()
            .filter(|i| !industry_wires.contains(i))
            .collect();
        assert!(
            missing.is_empty(),
            "industries without a variant: {missing:?}"
        );

        let peers = live_values("peerGroup");
        let peer_wires: Vec<_> = ScreenerPeerGroup::all()
            .iter()
            .map(|p| equity_wire(EquityPeerGroup.is(*p)))
            .collect();
        let empty = live_values("peerGroupEmpty");
        for wire in &peer_wires {
            assert!(peers.contains(wire), "{wire}");
            assert!(!empty.contains(wire), "{wire} matches no rows");
        }
        let missing: Vec<_> = peers
            .iter()
            .filter(|p| !peer_wires.contains(p) && !empty.contains(p))
            .collect();
        assert!(
            missing.is_empty(),
            "peer groups without a variant: {missing:?}"
        );

        let categories = live_values("fundCategory");
        let empty = live_values("fundCategoryEmpty");
        let category_wires: Vec<_> = ScreenerFundCategory::all()
            .iter()
            .map(|c| {
                let ScreenerFilter::Category(condition) = FundCategory.is(*c) else {
                    panic!("not a category filter")
                };
                FundField::category(&condition).unwrap().1.remove(0)
            })
            .collect();
        for wire in &category_wires {
            assert!(categories.contains(wire), "{wire}");
            assert!(!empty.contains(wire), "{wire} matches no rows");
        }
        let missing: Vec<_> = categories
            .iter()
            .filter(|c| !category_wires.contains(c) && !empty.contains(c))
            .collect();
        assert!(
            missing.is_empty(),
            "fund categories without a variant: {missing:?}"
        );
    }

    #[test]
    fn every_equity_field_has_request_and_response_keys() {
        for field in EquityField::all() {
            let (request, response) = field.keys().unwrap_or_else(|| panic!("{field}"));
            assert!(!request.is_empty() && !response.is_empty(), "{field}");
        }
    }

    #[test]
    fn every_fund_field_has_request_and_response_keys() {
        for field in FundField::all() {
            let (request, response) = field.keys().unwrap_or_else(|| panic!("{field}"));
            assert!(!request.is_empty() && !response.is_empty(), "{field}");
        }
    }

    #[test]
    fn request_keys_are_unique_per_screener() {
        let mut equity: Vec<_> = EquityField::all()
            .iter()
            .filter_map(|f| f.keys())
            .map(|k| k.0)
            .collect();
        equity.sort_unstable();
        equity.dedup();
        assert_eq!(equity.len(), EquityField::all().len());
    }

    fn body<F: WireField>(query: &ScreenerQuery<F>) -> Value {
        serde_json::to_value(WireQuery::from_query(query).unwrap()).unwrap()
    }

    #[test]
    fn nested_query_serializes_to_yahoo_body() {
        let query = EquityScreenerQuery::new()
            .count(10)
            .unwrap()
            .sort_by(EquityField::PeRatio, SortOrder::Ascending)
            .filter(EquityRegion.is(Region::UnitedStates))
            .filter(
                EquityField::PeRatio
                    .between(10.0, 25.0)
                    .or(EquitySector.any_of([Sector::Technology, Sector::Healthcare])),
            )
            .columns([EquityField::ReturnOnEquity, EquityField::Price]);
        let mut include = EquityField::BASE_COLUMNS.to_vec();
        include.push("returnonequity.lasttwelvemonths");
        assert_eq!(
            body(&query),
            json!({
                "size": 10,
                "offset": 0,
                "sortType": "ASC",
                "sortField": "peratio.lasttwelvemonths",
                "includeFields": include,
                "topOperator": "and",
                "query": {"operator": "and", "operands": [
                    {"operator": "eq", "operands": ["region", "us"]},
                    {"operator": "or", "operands": [
                        {"operator": "btwn", "operands": ["peratio.lasttwelvemonths", 10.0, 25.0]},
                        {"operator": "or", "operands": [
                            {"operator": "eq", "operands": ["sector", "Technology"]},
                            {"operator": "eq", "operands": ["sector", "Healthcare"]}
                        ]}
                    ]}
                ]},
                "quoteType": "EQUITY"
            })
        );
    }

    #[test]
    fn any_of_one_value_is_a_plain_eq() {
        let query = EquityScreenerQuery::new().filter(EquitySector.any_of([Sector::Energy]));
        assert_eq!(
            body(&query)["query"]["operands"],
            json!([{"operator": "eq", "operands": ["sector", "Energy"]}])
        );
    }

    #[test]
    fn empty_any_of_is_rejected() {
        let query = EquityScreenerQuery::new().filter(EquitySector.any_of([]));
        assert!(WireQuery::from_query(&query).is_err());
    }

    #[test]
    fn invalid_filters_are_rejected_when_the_query_runs() {
        let filters = [
            EquityFilter::all([]),
            EquityFilter::any([]),
            EquityFilter::all([EquityFilter::any([])]),
            EquityField::Beta.gt(f64::NAN),
            EquityField::Beta.lt(f64::INFINITY),
            EquityField::Beta.between(2.0, 1.0),
        ];
        for filter in filters {
            let query = EquityScreenerQuery::new().filter(filter);
            assert!(
                matches!(
                    WireQuery::from_query(&query),
                    Err(FinanceError::InvalidParameter { .. })
                ),
                "{query:?}"
            );
        }
    }

    #[test]
    fn a_query_without_a_filter_still_has_a_condition() {
        let query = FundScreenerQuery::new();
        let body = body(&query);
        assert_eq!(body["quoteType"], "MUTUALFUND");
        assert_eq!(body["query"]["operands"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn provider_filters_keep_free_form_strings() {
        let query = WireQuery::equity(
            [("sector", "Technology".to_string())],
            [
                (EquityField::MarketCap, Some(1e9), None),
                (EquityField::Beta, None, None),
            ],
            Some(5),
        )
        .unwrap();
        let body = serde_json::to_value(query).unwrap();
        assert_eq!(body["size"], 5);
        assert_eq!(
            body["query"]["operands"],
            json!([
                {"operator": "eq", "operands": ["sector", "Technology"]},
                {"operator": "gte", "operands": ["intradaymarketcap", 1e9]}
            ])
        );
    }

    #[test]
    fn provider_page_size_above_the_query_maximum_is_rejected() {
        let err = WireQuery::equity([], [], Some(251)).unwrap_err();
        assert!(matches!(
            err,
            FinanceError::InvalidParameter { ref param, .. } if param == "limit"
        ));
        let query = WireQuery::equity([], [], Some(250)).unwrap();
        assert_eq!(serde_json::to_value(query).unwrap()["size"], 250);
    }

    #[test]
    fn an_unfiltered_query_matches_on_a_field_every_record_has() {
        let query = WireQuery::from_query(
            &ScreenerQuery::<EquityField>::new()
                .sort_by(EquityField::EsgScore, SortOrder::Descending),
        )
        .unwrap();
        let body = serde_json::to_value(query).unwrap();
        assert_eq!(body["sortField"], "esg_score");
        assert_eq!(
            body["query"]["operands"],
            json!([{"operator": "gt", "operands": ["intradayprice", -1e18]}])
        );
    }
}
