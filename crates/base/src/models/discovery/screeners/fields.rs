//! Numeric screener fields and the units they are measured in.

use super::categories::{EquityCategoryCondition, FundCategoryCondition, ScreenerCategory};
use super::filter::{ScreenerComparison, ScreenerFilter};
use super::query::ScreenerQuoteType;
use finance_query_types::ParseEnumError;
use serde::{Deserialize, Serialize};

/// Unit a numeric screener field is measured in, for both filters and results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum ScreenerUnit {
    /// An amount of money in the listing currency.
    Currency,
    /// Percent points: `5.0` means 5%. Screener filters and result columns use percent
    /// points, while the ratio fields of `Quote` are fractions.
    Percent,
    /// A dimensionless multiple, such as a price-to-earnings ratio.
    Ratio,
    /// A whole number of shares, years or similar units.
    Count,
    /// A rating or score on the provider's own scale.
    Score,
}

/// A numeric field of a custom screener, implemented by [`EquityField`] and [`FundField`].
///
/// Sealed: only those two implement it.
pub trait ScreenerField:
    super::sealed::Sealed
    + Copy
    + Eq
    + std::hash::Hash
    + std::fmt::Debug
    + Send
    + Sync
    + Serialize
    + serde::de::DeserializeOwned
    + 'static
{
    /// Categorical conditions available alongside the numeric fields.
    type Category: ScreenerCategory;

    /// The quote type this field set screens.
    const QUOTE_TYPE: ScreenerQuoteType;

    /// Field the results are sorted by unless the query says otherwise.
    const DEFAULT_SORT: Self;

    /// The camelCase name the field has on every wire format.
    fn name(self) -> &'static str;

    /// The unit values of this field are measured in.
    fn unit(self) -> ScreenerUnit;

    /// One-line description of the field.
    fn description(self) -> &'static str;

    /// Every field, in table order.
    fn all() -> &'static [Self];

    /// Looks a field up by wire name.
    fn from_name(name: &str) -> Option<Self> {
        Self::all().iter().copied().find(|f| f.name() == name)
    }
}

macro_rules! screener_fields {
    (
        $(#[$meta:meta])*
        $enum:ident, $quote_type:ident, $category:ty, default_sort = $default:ident;
        $( $variant:ident, $name:literal, $unit:ident, $doc:literal; )*
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $enum {
            $( #[doc = $doc] $variant, )*
        }

        impl $enum {
            /// The camelCase name the field has on every wire format.
            pub fn name(self) -> &'static str {
                <Self as ScreenerField>::name(self)
            }

            /// The unit values of this field are measured in.
            pub fn unit(self) -> ScreenerUnit {
                <Self as ScreenerField>::unit(self)
            }

            /// Every field, in table order.
            pub fn all() -> &'static [Self] {
                <Self as ScreenerField>::all()
            }

            /// Matches values strictly greater than `value`.
            pub fn gt(self, value: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::compare(self, ScreenerComparison::Gt, value)
            }

            /// Matches values greater than or equal to `value`.
            pub fn gte(self, value: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::compare(self, ScreenerComparison::Gte, value)
            }

            /// Matches values strictly less than `value`.
            pub fn lt(self, value: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::compare(self, ScreenerComparison::Lt, value)
            }

            /// Matches values less than or equal to `value`.
            pub fn lte(self, value: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::compare(self, ScreenerComparison::Lte, value)
            }

            /// Matches values equal to `value`.
            pub fn eq(self, value: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::compare(self, ScreenerComparison::Eq, value)
            }

            /// Matches values between `low` and `high`, inclusive.
            pub fn between(self, low: f64, high: f64) -> ScreenerFilter<Self> {
                ScreenerFilter::between(self, low, high)
            }
        }

        impl super::sealed::Sealed for $enum {}

        impl ScreenerField for $enum {
            type Category = $category;
            const QUOTE_TYPE: ScreenerQuoteType = ScreenerQuoteType::$quote_type;
            const DEFAULT_SORT: Self = Self::$default;

            fn name(self) -> &'static str {
                match self { $( Self::$variant => $name, )* }
            }

            fn unit(self) -> ScreenerUnit {
                match self { $( Self::$variant => ScreenerUnit::$unit, )* }
            }

            fn description(self) -> &'static str {
                match self { $( Self::$variant => $doc, )* }
            }

            fn all() -> &'static [Self] {
                &[$( Self::$variant, )*]
            }
        }

        impl std::str::FromStr for $enum {
            type Err = ParseEnumError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                <Self as ScreenerField>::from_name(s)
                    .ok_or_else(|| ParseEnumError::new(stringify!($enum), s))
            }
        }

        impl std::fmt::Display for $enum {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(<Self as ScreenerField>::name(*self))
            }
        }

        impl Serialize for $enum {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(<Self as ScreenerField>::name(*self))
            }
        }

        impl<'de> Deserialize<'de> for $enum {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
                s.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

screener_fields! {
    /// Numeric fields of the equity screener, usable in filters, sorting and columns.
    ///
    /// Percent fields are percent points. Categorical fields such as region and sector
    /// are the unit structs [`EquityRegion`](super::categories::EquityRegion) and its siblings.
    ///
    /// ```
    /// # use finance_query_base as finance_query;
    /// use finance_query::EquityField;
    ///
    /// let filter = EquityField::PeRatio.between(10.0, 25.0);
    /// ```
    EquityField, Equity, EquityCategoryCondition, default_sort = MarketCap;
        Price, "price", Currency, "Last traded price.";
        ClosePrice, "closePrice", Currency, "Price at the previous close.";
        Change, "change", Currency, "Price change since the previous close.";
        ChangePercent, "changePercent", Percent, "Price change since the previous close, in percent.";
        FiftyTwoWeekHigh, "fiftyTwoWeekHigh", Currency, "52-week high, measured at the last close.";
        FiftyTwoWeekLow, "fiftyTwoWeekLow", Currency, "52-week low, measured at the last close.";
        FiftyTwoWeekChangePercent, "fiftyTwoWeekChangePercent", Percent, "Price change over the past 52 weeks, in percent.";
        MarketCap, "marketCap", Currency, "Market capitalization at the latest price.";
        MarketCapAtClose, "marketCapAtClose", Currency, "Market capitalization at the last close.";
        Beta, "beta", Ratio, "Beta against the market.";
        AvgVolume3M, "avgVolume3m", Count, "Average daily volume over three months.";
        InsiderOwnershipPercent, "insiderOwnershipPercent", Percent, "Share of shares held by insiders, in percent.";
        InstitutionalOwnershipPercent, "institutionalOwnershipPercent", Percent, "Share of shares held by institutions, in percent.";
        Volume, "volume", Count, "Volume traded in the current session.";
        CloseVolume, "closeVolume", Count, "Volume traded in the previous session.";
        ShortPercentOfSharesOutstanding, "shortPercentOfSharesOutstanding", Percent, "Short interest as a share of shares outstanding, in percent.";
        ShortInterest, "shortInterest", Count, "Shares sold short.";
        ShortPercentOfFloat, "shortPercentOfFloat", Percent, "Short interest as a share of the float, in percent.";
        DaysToCover, "daysToCover", Ratio, "Short interest divided by average daily volume.";
        ShortInterestChangePercent, "shortInterestChangePercent", Percent, "Change in short interest since the prior report, in percent.";
        BookValuePerShare, "bookValuePerShare", Currency, "Book value per share, trailing twelve months.";
        PriceToSales, "priceToSales", Ratio, "Market capitalization at close over trailing twelve month revenue.";
        EvToRevenue, "evToRevenue", Ratio, "Enterprise value at close over trailing twelve month revenue.";
        PriceToBook, "priceToBook", Ratio, "Price over book value per share, latest quarter.";
        PeRatio, "peRatio", Ratio, "Price over trailing twelve month earnings, at the latest price.";
        PriceToTangibleBook, "priceToTangibleBook", Ratio, "Price at close over tangible book value per share.";
        PegRatio5Y, "pegRatio5y", Ratio, "Price/earnings to growth over five years.";
        ConsecutiveDividendGrowthYears, "consecutiveDividendGrowthYears", Count, "Consecutive years of dividend growth.";
        ReturnOnAssets, "returnOnAssets", Percent, "Net income over total assets, trailing twelve months, in percent.";
        ReturnOnEquity, "returnOnEquity", Percent, "Net income over shareholder equity, trailing twelve months, in percent.";
        ForwardDividendPerShare, "forwardDividendPerShare", Currency, "Annualized forward dividend per share.";
        ForwardDividendYield, "forwardDividendYield", Percent, "Forward dividend over price, in percent.";
        ReturnOnTotalCapital, "returnOnTotalCapital", Percent, "Return on total capital, trailing twelve months, in percent.";
        EvToEbit, "evToEbit", Ratio, "Enterprise value at close over trailing twelve month EBIT.";
        NetDebtToEbitda, "netDebtToEbitda", Ratio, "Net debt over trailing twelve month EBITDA.";
        TotalDebtToEquity, "totalDebtToEquity", Percent, "Total debt over total equity, in percent.";
        LongTermDebtToEquity, "longTermDebtToEquity", Percent, "Long-term debt over total equity, in percent.";
        EbitToInterestExpense, "ebitToInterestExpense", Ratio, "EBIT over interest expense, trailing twelve months.";
        EbitdaToInterestExpense, "ebitdaToInterestExpense", Ratio, "EBITDA over interest expense, trailing twelve months.";
        EvToEbitda, "evToEbitda", Ratio, "Enterprise value at close over trailing twelve month EBITDA.";
        TotalDebtToEbitda, "totalDebtToEbitda", Ratio, "Total debt over trailing twelve month EBITDA.";
        QuickRatio, "quickRatio", Ratio, "Quick assets over current liabilities.";
        AltmanZScore, "altmanZScore", Score, "Altman Z-score, a bankruptcy-risk measure.";
        CurrentRatio, "currentRatio", Ratio, "Current assets over current liabilities.";
        OperatingCashFlowToCurrentLiabilities, "operatingCashFlowToCurrentLiabilities", Ratio, "Operating cash flow over current liabilities.";
        TotalRevenue, "totalRevenue", Currency, "Total revenue, trailing twelve months.";
        NetIncomeMargin, "netIncomeMargin", Percent, "Net income over revenue, trailing twelve months, in percent.";
        GrossProfit, "grossProfit", Currency, "Gross profit, trailing twelve months.";
        EbitdaGrowth1Y, "ebitdaGrowth1y", Percent, "One-year EBITDA growth, in percent.";
        EpsDilutedContinuingOps, "epsDilutedContinuingOps", Currency, "Diluted EPS from continuing operations, trailing twelve months.";
        QuarterlyRevenueGrowth, "quarterlyRevenueGrowth", Percent, "Revenue growth against the same quarter a year earlier, in percent.";
        EpsGrowth, "epsGrowth", Percent, "EPS growth, trailing twelve months, in percent.";
        NetIncome, "netIncome", Currency, "Net income, trailing twelve months.";
        Ebitda, "ebitda", Currency, "EBITDA, trailing twelve months.";
        EpsDilutedGrowth1Y, "epsDilutedGrowth1y", Percent, "One-year diluted EPS growth, in percent.";
        RevenueGrowth1Y, "revenueGrowth1y", Percent, "One-year revenue growth, in percent.";
        OperatingIncome, "operatingIncome", Currency, "Operating income, trailing twelve months.";
        NetIncomeGrowth1Y, "netIncomeGrowth1y", Percent, "One-year net income growth, in percent.";
        GrossProfitMargin, "grossProfitMargin", Percent, "Gross profit over revenue, trailing twelve months, in percent.";
        EbitdaMargin, "ebitdaMargin", Percent, "EBITDA over revenue, trailing twelve months, in percent.";
        Ebit, "ebit", Currency, "EBIT, trailing twelve months.";
        EpsBasicContinuingOps, "epsBasicContinuingOps", Currency, "Basic EPS from continuing operations, trailing twelve months.";
        EpsBasic, "epsBasic", Currency, "Basic EPS, trailing twelve months.";
        EpsDiluted, "epsDiluted", Currency, "Diluted EPS, trailing twelve months.";
        TotalAssets, "totalAssets", Currency, "Total assets, latest reported.";
        CommonSharesOutstanding, "commonSharesOutstanding", Count, "Common shares outstanding, latest reported.";
        TotalDebt, "totalDebt", Currency, "Total debt, latest reported.";
        TotalEquity, "totalEquity", Currency, "Total equity, latest reported.";
        TotalCurrentAssets, "totalCurrentAssets", Currency, "Total current assets, latest reported.";
        CashAndShortTermInvestments, "cashAndShortTermInvestments", Currency, "Cash and short-term investments, latest reported.";
        CommonEquity, "commonEquity", Currency, "Common equity, latest reported.";
        TotalCurrentLiabilities, "totalCurrentLiabilities", Currency, "Total current liabilities, latest reported.";
        SharesOutstanding, "sharesOutstanding", Count, "Total shares outstanding.";
        LeveredFreeCashFlow, "leveredFreeCashFlow", Currency, "Levered free cash flow, trailing twelve months.";
        CapitalExpenditure, "capitalExpenditure", Currency, "Capital expenditure, trailing twelve months.";
        CashFromOperations, "cashFromOperations", Currency, "Cash from operations, trailing twelve months.";
        LeveredFreeCashFlowGrowth1Y, "leveredFreeCashFlowGrowth1y", Percent, "One-year levered free cash flow growth, in percent.";
        UnleveredFreeCashFlow, "unleveredFreeCashFlow", Currency, "Unlevered free cash flow, trailing twelve months.";
        CashFromOperationsGrowth1Y, "cashFromOperationsGrowth1y", Percent, "One-year cash from operations growth, in percent.";
        EsgScore, "esgScore", Score, "Overall ESG score.";
        EnvironmentalScore, "environmentalScore", Score, "Environmental pillar score.";
        GovernanceScore, "governanceScore", Score, "Governance pillar score.";
        SocialScore, "socialScore", Score, "Social pillar score.";
        HighestControversy, "highestControversy", Score, "Highest ESG controversy level.";
}

screener_fields! {
    /// Numeric fields of the mutual fund screener, usable in filters, sorting and columns.
    ///
    /// ```
    /// # use finance_query_base as finance_query;
    /// use finance_query::FundField;
    ///
    /// let filter = FundField::RiskRating.lte(3.0);
    /// ```
    FundField, MutualFund, FundCategoryCondition, default_sort = Price;
        Price, "price", Currency, "Last traded price.";
        ClosePrice, "closePrice", Currency, "Price at the previous close.";
        Change, "change", Currency, "Price change since the previous close.";
        PerformanceRating, "performanceRating", Score, "Overall performance rating.";
        RiskRating, "riskRating", Score, "Overall risk rating.";
        MinInitialInvestment, "minInitialInvestment", Currency, "Minimum initial investment.";
        AnnualReturnCategoryRank1Y, "annualReturnCategoryRank1y", Count, "One-year return rank within the fund category.";
}
