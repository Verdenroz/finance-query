use finance_query::finance::CustomScreenerField;
use finance_query::{
    CustomScreenerResults, EquityExchange, EquityField, EquityIndustry, EquityPeerGroup,
    EquityRegion, EquityScreenerQuery, EquitySector, ExchangeCode, FundCategory, FundExchange,
    FundField, FundScreenerQuery, Industry, Region, Screener, ScreenerFilter, ScreenerFundCategory,
    ScreenerOptions, ScreenerPeerGroup, ScreenerQuery, Sector, SortOrder, finance,
};

const NO_BOUND: f64 = -1.0;

async fn page<F: CustomScreenerField>(query: ScreenerQuery<F>) -> CustomScreenerResults<F> {
    finance::custom_screener(&query).await.unwrap()
}

async fn field_findings<F: CustomScreenerField>(
    base: ScreenerQuery<F>,
    fresh: fn() -> ScreenerQuery<F>,
    gt: fn(F, f64) -> ScreenerFilter<F>,
) -> Vec<String> {
    let mut findings = Vec::new();
    for &field in F::all() {
        let name = field.name();
        let filtered = base
            .clone()
            .filter(gt(field, NO_BOUND))
            .columns([field])
            .count(50)
            .unwrap();
        match finance::custom_screener(&filtered).await {
            Err(e) => findings.push(format!("{name}: filter rejected: {e}")),
            Ok(p) if p.rows.is_empty() => findings.push(format!("{name}: filter matched nothing")),
            Ok(p) if p.rows.iter().all(|r| r.get(field).is_none()) => {
                findings.push(format!("{name}: never returned in {} rows", p.rows.len()))
            }
            Ok(_) => {}
        }
        let sorted = fresh()
            .sort_by(field, SortOrder::Descending)
            .count(5)
            .unwrap();
        if let Err(e) = finance::custom_screener(&sorted).await {
            findings.push(format!("{name}: sort rejected: {e}"));
        }
    }
    findings
}

#[tokio::test]
#[ignore = "requires network access"]
async fn every_equity_field_filters_sorts_and_returns() {
    let base = EquityScreenerQuery::new().filter(EquityRegion.is(Region::UnitedStates));
    let findings = field_findings(
        base,
        || EquityScreenerQuery::new().filter(EquityRegion.is(Region::UnitedStates)),
        EquityField::gt,
    )
    .await;
    assert!(
        findings.is_empty(),
        "{} findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

#[tokio::test]
#[ignore = "requires network access"]
async fn every_fund_field_filters_sorts_and_returns() {
    let base = FundScreenerQuery::new().filter(FundExchange.is(ExchangeCode::Nas));
    let findings = field_findings(
        base,
        || FundScreenerQuery::new().filter(FundExchange.is(ExchangeCode::Nas)),
        FundField::gt,
    )
    .await;
    assert!(
        findings.is_empty(),
        "{} findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

fn matches(row: &std::collections::BTreeMap<String, String>, key: &str, want: &[&str]) -> bool {
    row.get(key)
        .is_some_and(|got| want.iter().any(|w| got.eq_ignore_ascii_case(w)))
}

async fn category_matches<F: CustomScreenerField>(
    label: &str,
    key: &str,
    base: fn() -> ScreenerQuery<F>,
    is: ScreenerFilter<F>,
    is_want: &[&str],
    any_of: ScreenerFilter<F>,
    any_of_want: &[&str],
) {
    for (mode, filter, want) in [("is", is, is_want), ("any_of", any_of, any_of_want)] {
        let p = page(base().filter(filter).count(25).unwrap()).await;
        assert!(!p.rows.is_empty(), "{label} {mode}: no rows");
        for row in &p.rows {
            assert!(
                matches(row.categories(), key, want),
                "{label} {mode}: {} has {:?}, want one of {want:?}",
                row.quote().symbol,
                row.categories().get(key)
            );
        }
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn equity_categories_filter_with_is_and_any_of() {
    let cap = || EquityScreenerQuery::new().filter(EquityField::MarketCap.gt(1e9));
    category_matches(
        "region",
        "region",
        cap,
        EquityRegion.is(Region::UnitedStates),
        &["us"],
        EquityRegion.any_of([Region::UnitedStates, Region::Canada]),
        &["us", "ca"],
    )
    .await;
    category_matches(
        "sector",
        "sector",
        cap,
        EquitySector.is(Sector::Technology),
        &["Technology"],
        EquitySector.any_of([Sector::Technology, Sector::Energy]),
        &["Technology", "Energy"],
    )
    .await;
    category_matches(
        "industry",
        "industry",
        cap,
        EquityIndustry.is(Industry::ConsumerElectronics),
        &["Consumer Electronics"],
        EquityIndustry.any_of([Industry::ConsumerElectronics, Industry::Semiconductors]),
        &["Consumer Electronics", "Semiconductors"],
    )
    .await;
    category_matches(
        "exchange",
        "exchange",
        cap,
        EquityExchange.is(ExchangeCode::Nms),
        &["NMS"],
        EquityExchange.any_of([ExchangeCode::Nms, ExchangeCode::Nyq]),
        &["NMS", "NYQ"],
    )
    .await;
    let peers = [ScreenerPeerGroup::all()[0], ScreenerPeerGroup::all()[1]];
    category_matches(
        "peerGroup",
        "peerGroup",
        EquityScreenerQuery::new,
        EquityPeerGroup.is(peers[0]),
        &[peers[0].as_str()],
        EquityPeerGroup.any_of(peers),
        &[peers[0].as_str(), peers[1].as_str()],
    )
    .await;
}

#[tokio::test]
#[ignore = "requires network access"]
async fn fund_categories_filter_with_is_and_any_of() {
    let rated = || FundScreenerQuery::new().filter(FundField::PerformanceRating.gt(0.0));
    let categories = [
        ScreenerFundCategory::UsLargeBlend,
        ScreenerFundCategory::UsLargeGrowth,
    ];
    category_matches(
        "category",
        "category",
        rated,
        FundCategory.is(categories[0]),
        &["Large Blend"],
        FundCategory.any_of(categories),
        &["Large Blend", "Large Growth"],
    )
    .await;
    category_matches(
        "exchange",
        "exchange",
        rated,
        FundExchange.is(ExchangeCode::Nas),
        &["NAS"],
        FundExchange.any_of([ExchangeCode::Nas, ExchangeCode::Nms]),
        &["NAS", "NMS"],
    )
    .await;
}

#[tokio::test]
#[ignore = "requires network access"]
async fn a_nested_tree_returns_only_rows_that_satisfy_it() {
    let tech = EquitySector
        .is(Sector::Technology)
        .and(EquityField::MarketCap.gt(1e11));
    let energy = EquitySector
        .is(Sector::Energy)
        .and(EquityField::MarketCap.gt(5e10));
    let query = EquityScreenerQuery::new()
        .filter(EquityRegion.is(Region::UnitedStates).and(tech.or(energy)))
        .columns([EquityField::MarketCap])
        .count(50)
        .unwrap();
    let p = page(query).await;
    assert!(!p.rows.is_empty());
    for row in &p.rows {
        let cap = row.get(EquityField::MarketCap).unwrap();
        let sector = row.category(EquitySector).unwrap();
        let ok = (sector == Sector::Technology && cap > 1e11)
            || (sector == Sector::Energy && cap > 5e10);
        assert!(ok, "{} {sector:?} {cap}", row.quote().symbol);
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn percent_fields_filter_in_percent_points() {
    let query = EquityScreenerQuery::new()
        .filter(EquityRegion.is(Region::UnitedStates))
        .filter(EquityField::ForwardDividendYield.gt(3.0))
        .columns([EquityField::ForwardDividendYield])
        .count(25)
        .unwrap();
    let p = page(query).await;
    assert!(!p.rows.is_empty());
    for row in &p.rows {
        let yld = row.get(EquityField::ForwardDividendYield).unwrap();
        assert!(yld > 3.0, "{} yields {yld}", row.quote().symbol);
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn sort_by_orders_rows_in_both_directions() {
    for (order, descending) in [(SortOrder::Descending, true), (SortOrder::Ascending, false)] {
        let query = EquityScreenerQuery::new()
            .filter(EquityRegion.is(Region::UnitedStates))
            .filter(EquityField::MarketCap.gt(1e9))
            .sort_by(EquityField::MarketCap, order)
            .columns([EquityField::MarketCap])
            .count(25)
            .unwrap();
        let caps: Vec<f64> = page(query)
            .await
            .rows
            .iter()
            .map(|r| r.get(EquityField::MarketCap).unwrap())
            .collect();
        assert!(caps.len() > 1);
        let ordered = caps.windows(2).all(|w| {
            if descending {
                w[0] >= w[1]
            } else {
                w[0] <= w[1]
            }
        });
        assert!(ordered, "{order:?}: {caps:?}");
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn page_after_returns_a_disjoint_consistent_next_page() {
    let query = EquityScreenerQuery::new()
        .filter(EquityRegion.is(Region::UnitedStates))
        .filter(EquityField::MarketCap.gt(1e9))
        .sort_by(EquityField::MarketCap, SortOrder::Descending)
        .count(10)
        .unwrap();
    let first = page(query.clone()).await;
    assert_eq!(first.skipped, 0);
    assert!(first.has_more());
    assert!(first.total.unwrap() > 10);
    let next_query = query.page_after(&first).unwrap();
    let second = page(next_query).await;
    assert_eq!(second.skipped, 0);
    assert_eq!(second.offset, 10);
    assert!(second.total.unwrap().abs_diff(first.total.unwrap()) <= first.total.unwrap() / 100);
    let seen: std::collections::HashSet<_> = first.rows.iter().map(|r| &r.quote().symbol).collect();
    assert!(
        second
            .rows
            .iter()
            .all(|r| !seen.contains(&r.quote().symbol))
    );
}

#[tokio::test]
#[ignore = "requires network access"]
async fn the_presets_return_rows() {
    for (name, query) in [
        ("most_shorted", EquityScreenerQuery::most_shorted()),
        ("high_dividend", EquityScreenerQuery::high_dividend()),
        ("large_cap_growth", EquityScreenerQuery::large_cap_growth()),
    ] {
        let p = page(query.count(5).unwrap()).await;
        assert!(!p.rows.is_empty(), "{name}");
        assert_eq!(p.skipped, 0, "{name}");
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn every_predefined_screener_returns_rows() {
    let mut empty = Vec::new();
    for &screener in Screener::all() {
        match finance::screener(screener, &ScreenerOptions::new().count(5).unwrap()).await {
            Ok(r) if !r.quotes.is_empty() => {}
            Ok(_) => empty.push(format!("{screener:?}: no rows")),
            Err(e) => empty.push(format!("{screener:?}: {e}")),
        }
    }
    assert!(empty.is_empty(), "{}", empty.join("\n"));
}

#[tokio::test]
#[ignore = "requires network access"]
async fn every_categorical_value_matches_rows() {
    let mut rejected = Vec::new();
    let mut empty = Vec::new();
    for &c in ScreenerFundCategory::all() {
        let q = FundScreenerQuery::new()
            .filter(FundCategory.is(c))
            .count(1)
            .unwrap();
        match finance::custom_screener(&q).await {
            Ok(p) if p.total == Some(0) => empty.push(format!("fund category {}", c.as_str())),
            Ok(_) => {}
            Err(e) => rejected.push(format!("fund category {}: {e}", c.as_str())),
        }
    }
    for &c in ScreenerPeerGroup::all() {
        let q = EquityScreenerQuery::new()
            .filter(EquityPeerGroup.is(c))
            .count(1)
            .unwrap();
        match finance::custom_screener(&q).await {
            Ok(p) if p.total == Some(0) => empty.push(format!("peer group {}", c.as_str())),
            Ok(_) => {}
            Err(e) => rejected.push(format!("peer group {}: {e}", c.as_str())),
        }
    }
    for &c in Industry::all() {
        let q = EquityScreenerQuery::new()
            .filter(EquityIndustry.is(c))
            .count(1)
            .unwrap();
        match finance::custom_screener(&q).await {
            Ok(p) if p.total == Some(0) => empty.push(format!("industry {c:?}")),
            Ok(_) => {}
            Err(e) => rejected.push(format!("industry {c:?}: {e}")),
        }
    }
    assert!(rejected.is_empty(), "{}", rejected.join("\n"));
    assert!(
        empty.is_empty(),
        "{} values match nothing:\n{}",
        empty.len(),
        empty.join("\n")
    );
}

async fn round_trip<F: CustomScreenerField>(fresh: fn() -> ScreenerQuery<F>, required: &[&str]) {
    let rows = page(fresh().count(250).unwrap()).await.rows;
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for (name, value) in rows.iter().flat_map(|r| r.categories().iter()) {
        let filter: Result<ScreenerFilter<F>, _> =
            serde_json::from_value(serde_json::json!({"field": name, "op": "is", "value": value}));
        let Ok(filter) = filter else { continue };
        match finance::custom_screener(&fresh().filter(filter).count(1).unwrap()).await {
            Ok(p) if p.total.unwrap_or(0) > 0 => *seen.entry(name.clone()).or_default() += 1,
            Ok(_) => failures.push(format!("{name}={value}: matched nothing")),
            Err(e) => failures.push(format!("{name}={value}: {e}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for name in required {
        assert!(
            seen.contains_key(*name),
            "{name} never round-tripped: {seen:?}"
        );
    }
}

#[tokio::test]
#[ignore = "requires network access"]
async fn an_equity_rows_categories_filter_back_to_rows() {
    round_trip(EquityScreenerQuery::new, &["region", "sector", "industry"]).await;
}

#[tokio::test]
#[ignore = "requires network access"]
async fn a_fund_rows_categories_filter_back_to_rows() {
    round_trip(FundScreenerQuery::new, &["category", "exchange"]).await;
}

#[tokio::test]
#[ignore = "requires network access"]
async fn an_unfiltered_query_sorted_by_a_sparse_field_matches_as_many_as_by_market_cap() {
    let by_cap = page(EquityScreenerQuery::new().count(1).unwrap())
        .await
        .total
        .unwrap();
    let by_esg = page(
        EquityScreenerQuery::new()
            .sort_by(EquityField::EsgScore, SortOrder::Descending)
            .count(1)
            .unwrap(),
    )
    .await
    .total
    .unwrap();
    assert!(
        by_esg.abs_diff(by_cap) < by_cap / 100,
        "{by_esg} vs {by_cap}"
    );
}

#[tokio::test]
#[ignore = "requires network access"]
async fn every_industry_slug_resolves_on_the_industry_endpoint() {
    let mut failures = Vec::new();
    for industry in Industry::all() {
        if let Err(e) = finance::industry(*industry).await {
            failures.push(format!("{}: {e}", industry.as_slug()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
