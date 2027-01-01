//! Per-symbol analyst and disclosure fields: recommendation trend, grading
//! history, earnings estimates/history, SEC EDGAR facts/submissions, and
//! earnings call transcripts.

use async_graphql::{Context, Object, Result};

use super::{exec_symbol_gql, relabel_symbol, resolve_gql_lang};
use crate::AppState;
use crate::graphql::error::{bad_request, exec_gql, from_gql_json, to_gql_error};
use crate::graphql::types::{
    analysis::{
        GqlEarningsHistory, GqlEarningsSurpriseHistory, GqlEarningsTrend, GqlRecommendationTrend,
        GqlUpgradeDowngradeHistory,
    },
    company_profile::GqlCompanyProfile,
    edgar::{GqlEdgarFiling, GqlEdgarSubmissions, GqlFactConcept, GqlFactDataPoint},
    transcript::GqlEarningsTranscript,
};
use crate::limits::SYMBOL_COMPLEXITY;

pub(super) struct TickerAnalysisQuery {
    pub(super) symbol: String,
}

#[Object]
impl TickerAnalysisQuery {
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn recommendation_trend(&self, ctx: &Context<'_>) -> Result<GqlRecommendationTrend> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::analysis::get_recommendation_trend(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn grading_history(&self, ctx: &Context<'_>) -> Result<GqlUpgradeDowngradeHistory> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::analysis::get_grading_history(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn earnings_estimate(&self, ctx: &Context<'_>) -> Result<GqlEarningsTrend> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::analysis::get_earnings_trend(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn earnings_history(&self, ctx: &Context<'_>) -> Result<GqlEarningsHistory> {
        let state = ctx.data::<AppState>()?;
        exec_gql(crate::services::analysis::get_earnings_history(
            &state.cache,
            &self.symbol,
        ))
        .await
    }

    /// Company identity/classification profile from the configured fundamentals provider.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn company_profile(&self, ctx: &Context<'_>) -> Result<GqlCompanyProfile> {
        let state = ctx.data::<AppState>()?;
        exec_symbol_gql(
            &self.symbol,
            crate::services::analysis::get_company_profile(
                &state.cache,
                &state.providers,
                &self.symbol,
            ),
        )
        .await
    }

    /// Earnings-surprise history (currently FMP and Alpha Vantage).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn earnings_surprises(&self, ctx: &Context<'_>) -> Result<GqlEarningsSurpriseHistory> {
        let state = ctx.data::<AppState>()?;
        let mut json = crate::services::analysis::get_earnings_surprises(
            &state.cache,
            &state.providers,
            &self.symbol,
        )
        .await
        .map_err(to_gql_error)?;
        json["surprises"] = relabel_symbol(json["surprises"].take(), &self.symbol);
        from_gql_json(json)
    }

    /// Earnings call transcript from the routed corporate provider (Yahoo or
    /// Alpha Vantage). Unlike [`transcript`](Self::transcript), which is
    /// always Yahoo, it has no paragraphs for providers that only return text.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn earnings_transcript(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Fiscal quarter (Q1, Q2, Q3, Q4). Omitted = latest (Yahoo only).")]
        quarter: Option<String>,
        #[graphql(desc = "Fiscal year. Omitted with quarter = latest (Yahoo only).")] year: Option<
            i32,
        >,
    ) -> Result<GqlEarningsTranscript> {
        let state = ctx.data::<AppState>()?;
        exec_symbol_gql(
            &self.symbol,
            crate::services::analysis::get_earnings_transcript(
                &state.cache,
                &state.providers,
                &self.symbol,
                parse_quarter(quarter)?,
                year,
            ),
        )
        .await
    }

    /// SEC EDGAR company facts (XBRL) for this symbol.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn edgar_facts(
        &self,
        ctx: &Context<'_>,
        #[graphql(
            desc = "XBRL taxonomy (default: us-gaap). For ifrs-full or dei, also pass concepts.",
            default_with = "\"us-gaap\".to_string()"
        )]
        taxonomy: String,
        #[graphql(
            desc = "Filter to specific concepts. Omitted = headline us-gaap financial concepts."
        )]
        concepts: Option<Vec<String>>,
    ) -> Result<Vec<GqlFactConcept>> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::edgar::get_facts(&state.cache, &self.symbol)
            .await
            .map_err(to_gql_error)?;
        let facts: finance_query::CompanyFacts = from_gql_json(json)?;
        let taxonomy_facts = facts.facts.get(&taxonomy);
        let default_concepts: &[&str] = &[
            "Revenues",
            "CostOfRevenue",
            "GrossProfit",
            "OperatingIncomeLoss",
            "NetIncomeLoss",
            "EarningsPerShareBasic",
            "EarningsPerShareDiluted",
            "Assets",
            "AssetsCurrent",
            "Liabilities",
            "LiabilitiesCurrent",
            "StockholdersEquity",
            "CashAndCashEquivalentsAtCarryingValue",
            "LongTermDebtNoncurrent",
            "NetCashProvidedByUsedInOperatingActivities",
            "NetCashProvidedByUsedInInvestingActivities",
            "NetCashProvidedByUsedInFinancingActivities",
        ];
        let concept_set: Vec<&str> = match &concepts {
            Some(c) => c.iter().map(|s| s.as_str()).collect(),
            None => default_concepts.to_vec(),
        };
        let mut result = Vec::new();
        let Some(tf) = taxonomy_facts else {
            return Ok(result);
        };
        for concept_name in &concept_set {
            let Some(fc) = tf.0.get(*concept_name) else {
                continue;
            };
            for (unit, data_points) in &fc.units {
                result.push(GqlFactConcept {
                    concept: concept_name.to_string(),
                    label: fc.label.clone(),
                    description: fc.description.clone(),
                    taxonomy: taxonomy.clone(),
                    unit: unit.clone(),
                    data_points: data_points
                        .iter()
                        .map(|dp| GqlFactDataPoint {
                            start: dp.start.map(|d| d.to_string()),
                            end: dp.end.map(|d| d.to_string()),
                            val: dp.val,
                            accn: dp.accn.clone(),
                            fy: dp.fy,
                            fp: dp.fp.clone(),
                            form: dp.form.clone(),
                            filed: dp.filing_date.map(|d| d.to_string()),
                            frame: dp.frame.clone(),
                        })
                        .collect(),
                });
            }
        }
        Ok(result)
    }

    /// SEC EDGAR filing submissions for this symbol.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn edgar_submissions(&self, ctx: &Context<'_>) -> Result<GqlEdgarSubmissions> {
        let state = ctx.data::<AppState>()?;
        let json = crate::services::edgar::get_submissions(&state.cache, &self.symbol)
            .await
            .map_err(to_gql_error)?;
        let submissions: finance_query::EdgarSubmissions = from_gql_json(json)?;
        let filings: Vec<GqlEdgarFiling> = submissions
            .filings
            .map(|f| f.recent)
            .unwrap_or_default()
            .into_iter()
            .map(|f| GqlEdgarFiling {
                accession_number: f.accession_number,
                filing_date: f.filing_date.map(|d| d.to_string()),
                report_date: f.report_date.map(|d| d.to_string()),
                form: f.form,
                size: f.size.map(|s| s as i64),
                primary_document: f.primary_document,
                primary_doc_description: f.primary_doc_description,
            })
            .collect();
        Ok(GqlEdgarSubmissions {
            cik: submissions.cik,
            name: submissions.name,
            tickers: submissions.tickers,
            exchanges: submissions.exchanges,
            sic: submissions.sic,
            sic_description: submissions.sic_description,
            fiscal_year_end: submissions.fiscal_year_end,
            category: submissions.category,
            ein: submissions.ein,
            entity_type: submissions.entity_type,
            state_of_incorporation: submissions.state_of_incorporation,
            website: submissions.website,
            insider_transaction_for_owner_exists: submissions.insider_transaction_for_owner_exists,
            insider_transaction_for_issuer_exists: submissions
                .insider_transaction_for_issuer_exists,
            filings,
        })
    }

    /// Latest earnings call transcript for this symbol (or a specific quarter/year).
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn transcript(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Fiscal quarter (Q1, Q2, Q3, Q4). Omitted = latest.")] quarter: Option<
            String,
        >,
        #[graphql(desc = "Fiscal year. Omitted with quarter = latest.")] year: Option<i32>,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
    ) -> Result<GqlEarningsTranscript> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        exec_symbol_gql(
            &self.symbol,
            crate::services::transcripts::get_transcript(
                &state.cache,
                &self.symbol,
                parse_quarter(quarter)?,
                year,
                lang.as_deref(),
            ),
        )
        .await
    }

    /// Earnings call transcripts for this symbol.
    #[graphql(complexity = "SYMBOL_COMPLEXITY + child_complexity")]
    async fn transcripts(
        &self,
        ctx: &Context<'_>,
        #[graphql(default)] limit: Option<i32>,
        #[graphql(desc = "Target language for translated text fields (BCP 47)")] lang: Option<
            String,
        >,
    ) -> Result<Vec<GqlEarningsTranscript>> {
        let state = ctx.data::<AppState>()?;
        let lang = resolve_gql_lang(lang.as_deref());
        exec_symbol_gql(
            &self.symbol,
            crate::services::transcripts::get_transcripts(
                &state.cache,
                &self.symbol,
                limit.map(|l| l as u32),
                lang.as_deref(),
            ),
        )
        .await
    }
}

fn parse_quarter(quarter: Option<String>) -> Result<Option<finance_query::FiscalQuarter>> {
    quarter
        .map(|q| {
            q.parse()
                .map_err(|e: finance_query::ParseEnumError| bad_request(e.to_string()))
        })
        .transpose()
}
