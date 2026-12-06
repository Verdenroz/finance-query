//! The core crate's `adapters` and `providers` stay provider-neutral, and
//! `adapters/common` must not gate on a provider feature. The crate graph
//! already stops core from naming a provider crate.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use syn::meta::ParseNestedMeta;
use syn::visit::Visit;
use syn::{Attribute, Expr, Item, LitStr, Macro, Token};

/// Modules of `crates/base/src/adapters` that are not provider adapters.
/// Edgar, FRED and Yahoo stay in core by design.
const ADAPTERS_NEUTRAL: &[&str] = &["common", "keys", "singleton", "edgar", "fred", "yahoo"];

/// Modules of `crates/base/src/providers` that are not provider bridges. Edgar,
/// FRED and Yahoo stay in core by design; the helper functions re-exported at the root are not
/// modules, so they never count.
const PROVIDERS_NEUTRAL: &[&str] = &[
    "adapter",
    "build",
    "convert",
    "custom_adapter_tests",
    "edgar",
    "extensions",
    "fred",
    "health",
    "local_exchanges",
    "market_calendar",
    "mock",
    "operation",
    "page",
    "retry",
    "routes",
    "set",
    "statement_metrics",
    "stock_bars",
    "stock_listing",
    "tests",
    "types",
    "yahoo",
    "yahoo_ttm",
];

fn manifest(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source dir is readable") {
        let path = entry.expect("dir entry is readable").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn files_under(relative_dir: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    rust_files(&manifest(relative_dir), &mut files);
    files
}

fn relative(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .expect("path is under the manifest dir")
        .to_string_lossy()
        .replace('\\', "/")
}

fn parse(source: &str) -> syn::File {
    syn::parse_file(source).expect("source file parses")
}

fn parse_at(relative: &str) -> syn::File {
    parse(&std::fs::read_to_string(manifest(relative)).expect("source file is readable"))
}

fn collect_features(meta: ParseNestedMeta, out: &mut Vec<String>) -> syn::Result<()> {
    if meta.path.is_ident("feature") {
        out.push(meta.value()?.parse::<LitStr>()?.value());
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|inner| collect_features(inner, out))?;
    } else if meta.input.peek(Token![=]) {
        meta.value()?.parse::<Expr>()?;
    }
    Ok(())
}

fn cfg_features(attr: &Attribute, out: &mut Vec<String>) {
    if attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr") {
        attr.parse_nested_meta(|meta| collect_features(meta, out))
            .expect("cfg attribute parses");
    }
}

fn provider_features() -> &'static BTreeSet<String> {
    static FEATURES: OnceLock<BTreeSet<String>> = OnceLock::new();
    FEATURES.get_or_init(|| {
        let root = std::fs::read_to_string(manifest("../../Cargo.toml"))
            .expect("root manifest is readable");
        let features = root
            .split("\n[features]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .expect("root manifest has a features table");
        features
            .lines()
            .filter(|line| line.contains("\"dep:finance-query-") && !line.contains("-backtesting"))
            .filter_map(|line| line.split(" =").next())
            .map(str::to_string)
            .collect()
    })
}

struct Scanner {
    found: BTreeSet<String>,
}

impl Scanner {
    fn record(&mut self, features: Vec<String>) {
        let provider = provider_features();
        self.found.extend(
            features
                .into_iter()
                .filter(|feature| provider.contains(feature)),
        );
    }
}

impl<'ast> Visit<'ast> for Scanner {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        let mut features = Vec::new();
        cfg_features(attr, &mut features);
        self.record(features);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if mac.path.is_ident("cfg") {
            let mut features = Vec::new();
            mac.parse_body_with(syn::meta::parser(|meta| {
                collect_features(meta, &mut features)
            }))
            .expect("cfg! body parses");
            self.record(features);
        }
    }
}

fn provider_features_in(source: &str) -> Vec<String> {
    let mut scanner = Scanner {
        found: BTreeSet::new(),
    };
    scanner.visit_file(&parse(source));
    scanner.found.into_iter().collect()
}

fn derived_mods(relative: &str) -> Vec<String> {
    parse_at(relative)
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) if module.content.is_none() => Some(module.ident.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn core_module_lists_name_only_neutral_modules() {
    let mut offenders = Vec::new();
    for (relative, neutral) in [
        ("src/adapters/mod.rs", ADAPTERS_NEUTRAL),
        ("src/providers/mod.rs", PROVIDERS_NEUTRAL),
    ] {
        for name in derived_mods(relative) {
            if !neutral.contains(&name.as_str()) {
                offenders.push(format!("{relative}: {name}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "core names provider modules:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn adapters_common_is_provider_neutral() {
    let mut offenders = Vec::new();
    for path in files_under("src/adapters/common") {
        let source = std::fs::read_to_string(&path).expect("source file is readable");
        let found = provider_features_in(&source);
        if !found.is_empty() {
            offenders.push(format!("{}: {}", relative(&path), found.join(", ")));
        }
    }
    assert!(
        offenders.is_empty(),
        "adapters/common gates on a provider feature:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn provider_features_come_from_the_root_manifest() {
    let features = provider_features();
    assert!(features.contains("fmp") && features.contains("senatetrades"));
    assert!(!features.contains("dataframe") && !features.contains("backtesting"));
}

#[test]
fn scanner_flags_provider_features() {
    assert_eq!(
        provider_features_in("#[cfg(feature = \"fmp\")]\nfn f() {}"),
        ["fmp"]
    );
    assert_eq!(
        provider_features_in("#[cfg(any(test, not(feature = \"crypto\")))]\nfn f() {}"),
        ["crypto"]
    );
    assert_eq!(
        provider_features_in("#[cfg_attr(feature = \"fmp\", derive(Debug))]\nstruct S;"),
        ["fmp"]
    );
    assert_eq!(
        provider_features_in("fn f() -> bool { cfg!(feature = \"fmp\") }"),
        ["fmp"]
    );
    assert!(provider_features_in("#[cfg(feature = \"dataframe\")]\nfn f() {}").is_empty());
}
