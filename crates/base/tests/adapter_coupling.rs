//! The core crate holds no provider adapter: `kit` and `providers` stay
//! provider-neutral, `kit/common` must not gate on a provider feature, and
//! no source or manifest entry names a provider crate.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use syn::meta::ParseNestedMeta;
use syn::visit::Visit;
use syn::{Attribute, Expr, Item, LitStr, Macro, Token};

/// Modules of `crates/base/src/kit`: the shared provider kit. No provider
/// adapter lives in core.
const KIT_NEUTRAL: &[&str] = &["common", "keys", "singleton"];

/// Workspace crates under `crates/` that core may depend on or name; every
/// other one is a provider.
const NON_PROVIDER_CRATES: &[&str] = &["base", "types", "derive", "backtesting"];

/// Modules of `crates/base/src/providers` that are not provider bridges. The two
/// offline local providers stay in core by design; the helper functions
/// re-exported at the root are not modules, so they never count.
const PROVIDERS_NEUTRAL: &[&str] = &[
    "adapter",
    "build",
    "convert",
    "custom_adapter_tests",
    "extensions",
    "health",
    "local_exchanges",
    "market_calendar",
    "mock",
    "operation",
    "options",
    "page",
    "retry",
    "routes",
    "set",
    "statement_metrics",
    "stock_bars",
    "stock_listing",
    "tests",
    "types",
];

fn provider_crates() -> Vec<String> {
    let mut crates = Vec::new();
    for entry in std::fs::read_dir(manifest("..")).expect("crates dir is readable") {
        let name = entry
            .expect("dir entry is readable")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if !NON_PROVIDER_CRATES.contains(&name.as_str()) {
            crates.push(name);
        }
    }
    crates.sort();
    crates
}

fn entry_names(relative_dir: &str) -> BTreeSet<String> {
    std::fs::read_dir(manifest(relative_dir))
        .expect("source dir is readable")
        .map(|entry| {
            entry
                .expect("dir entry is readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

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
        ("src/kit/mod.rs", KIT_NEUTRAL),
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
fn kit_common_is_provider_neutral() {
    let mut offenders = Vec::new();
    for path in files_under("src/kit/common") {
        let source = std::fs::read_to_string(&path).expect("source file is readable");
        let found = provider_features_in(&source);
        if !found.is_empty() {
            offenders.push(format!("{}: {}", relative(&path), found.join(", ")));
        }
    }
    assert!(
        offenders.is_empty(),
        "kit/common gates on a provider feature:\n{}",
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
        provider_features_in("#[cfg(any(test, not(feature = \"coingecko\")))]\nfn f() {}"),
        ["coingecko"]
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

struct CrateNames {
    banned: BTreeSet<String>,
    found: BTreeSet<String>,
}

impl CrateNames {
    fn check(&mut self, name: &str) {
        if self.banned.contains(name) {
            self.found.insert(name.to_string());
        }
    }
}

impl<'ast> Visit<'ast> for CrateNames {
    fn visit_ident(&mut self, ident: &'ast syn::Ident) {
        self.check(&ident.to_string());
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        let tokens = mac.tokens.to_string();
        for word in tokens.split(|c: char| !c.is_alphanumeric() && c != '_') {
            self.check(word);
        }
        syn::visit::visit_macro(self, mac);
    }
}

fn provider_crate_names_in(source: &str) -> Vec<String> {
    let mut names = CrateNames {
        banned: provider_crates()
            .iter()
            .map(|name| format!("finance_query_{name}"))
            .collect(),
        found: BTreeSet::new(),
    };
    names.visit_file(&parse(source));
    names.found.into_iter().collect()
}

#[test]
fn kit_holds_only_the_shared_modules() {
    let expected: BTreeSet<String> = KIT_NEUTRAL
        .iter()
        .flat_map(|name| [name.to_string(), format!("{name}.rs")])
        .chain(["mod.rs".to_string()])
        .collect();
    let extra: Vec<String> = entry_names("src/kit")
        .into_iter()
        .filter(|name| !expected.contains(name))
        .collect();
    assert!(
        extra.is_empty(),
        "crates/base/src/kit holds only the shared provider kit ({}). A data source belongs in \
         its own crate under crates/, registered in src/providers/registry.rs, not in base:\n{}",
        KIT_NEUTRAL.join(", "),
        extra.join("\n")
    );
    assert!(
        !manifest("src/adapters").exists(),
        "crates/base/src/adapters must not exist: shared plumbing lives in src/kit and data \
         sources live in their own crates under crates/"
    );
}

#[test]
fn providers_dir_holds_no_provider_bridge() {
    let extra: Vec<String> = entry_names("src/providers")
        .into_iter()
        .filter(|name| {
            let stem = name.strip_suffix(".rs").unwrap_or(name);
            stem != "mod" && !PROVIDERS_NEUTRAL.contains(&stem)
        })
        .collect();
    assert!(
        extra.is_empty(),
        "crates/base/src/providers holds dispatch machinery and the two offline local providers \
         (local_exchanges, market_calendar) only. A provider bridge belongs in its crate under \
         crates/<name>/, registered in src/providers/registry.rs:\n{}",
        extra.join("\n")
    );
}

#[test]
fn manifest_depends_on_no_provider_crate() {
    let manifest_text =
        std::fs::read_to_string(manifest("Cargo.toml")).expect("manifest is readable");
    let providers = provider_crates();
    let offenders: Vec<&str> = manifest_text
        .lines()
        .filter(|line| {
            providers.iter().any(|name| {
                line.trim_start()
                    .starts_with(&format!("finance-query-{name}"))
            })
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "crates/base must not depend on a provider crate; the dependency points from the \
         provider crate to base, and the facade wires them together:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn provider_crates_depend_on_no_other_provider_crate() {
    let providers = provider_crates();
    let mut offenders = Vec::new();
    for name in &providers {
        let text = std::fs::read_to_string(manifest(&format!("../{name}/Cargo.toml")))
            .expect("provider manifest is readable");
        let mut in_dependencies = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_dependencies = line.contains("dependencies");
            }
            if !in_dependencies {
                continue;
            }
            let entry = line.trim_start_matches('[');
            for other in providers.iter().filter(|other| *other != name) {
                if entry.starts_with(&format!("finance-query-{other}"))
                    || entry.starts_with(&format!("dependencies.finance-query-{other}"))
                {
                    offenders.push(format!("crates/{name}/Cargo.toml: {other}"));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a provider crate depends on base and never on another provider; the facade wires \
         providers together, so compose them in src/providers (or hand the crate a hook):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn sources_name_no_provider_crate() {
    let mut offenders = Vec::new();
    for path in files_under("src") {
        let source = std::fs::read_to_string(&path).expect("source file is readable");
        let found = provider_crate_names_in(&source);
        if !found.is_empty() {
            offenders.push(format!("{}: {}", relative(&path), found.join(", ")));
        }
    }
    assert!(
        offenders.is_empty(),
        "base must not name a provider crate. Move the code that needs it into that crate or \
         the facade (src/), and keep base's side a capability trait:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn provider_crates_cover_every_data_source() {
    let crates = provider_crates();
    for name in ["yahoo", "edgar", "fred"] {
        assert!(crates.iter().any(|found| found == name));
    }
    assert!(
        !crates
            .iter()
            .any(|name| NON_PROVIDER_CRATES.contains(&name.as_str()))
    );
}

#[test]
fn crate_name_scanner_flags_code_not_prose() {
    assert_eq!(
        provider_crate_names_in("use finance_query_yahoo::Client;"),
        ["finance_query_yahoo"]
    );
    assert_eq!(
        provider_crate_names_in("fn f() { finance_query_fred::init(); }"),
        ["finance_query_fred"]
    );
    assert_eq!(
        provider_crate_names_in("fn f() { m!(finance_query_edgar::x); }"),
        ["finance_query_edgar"]
    );
    assert!(
        provider_crate_names_in(
            "//! finance_query_yahoo\n/// finance_query_fred\nfn f() { let _ = \"finance_query_edgar\"; }"
        )
        .is_empty()
    );
}
