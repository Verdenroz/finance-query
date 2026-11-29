//! Library logs stay under `finance_query::*` so `RUST_LOG=finance_query=...` keeps matching.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use finance_query::{Provider, Providers, format::Raw};
use mockito::{Matcher, Server};
use syn::visit::Visit;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

const SUMMARY: &str = include_str!("../fixtures/yahoo/quote_summary_price.json");
const LEVELS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

struct Untargeted<'a> {
    file: &'a Path,
    found: Vec<String>,
}

impl<'ast> Visit<'ast> for Untargeted<'_> {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let segments: Vec<_> = mac
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        let is_tracing = match segments.as_slice() {
            [level] => LEVELS.contains(&level.as_str()),
            [krate, level] => krate == "tracing" && LEVELS.contains(&level.as_str()),
            _ => false,
        };
        if is_tracing && !mac.tokens.to_string().starts_with("target") {
            self.found
                .push(format!("{}: {}", self.file.display(), segments.join("::")));
        }
        syn::visit::visit_macro(self, mac);
    }
}

#[test]
fn every_tracing_macro_pins_a_target() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    if let Ok(crates) = fs::read_dir(root.join("crates")) {
        for krate in crates {
            rust_files(&krate.unwrap().path().join("src"), &mut files);
        }
    }
    let mut found = Vec::new();
    for file in &files {
        let ast = syn::parse_file(&fs::read_to_string(file).unwrap()).unwrap();
        let mut visitor = Untargeted {
            file,
            found: Vec::new(),
        };
        visitor.visit_file(&ast);
        found.extend(visitor.found);
    }
    assert!(
        found.is_empty(),
        "tracing macros without `target:`: {found:#?}"
    );
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<String>>>);

impl Subscriber for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        if meta
            .module_path()
            .is_some_and(|m| m.starts_with("finance_query"))
        {
            self.0.lock().unwrap().push(meta.target().to_owned());
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[tokio::test]
async fn yahoo_call_logs_under_the_facade_target() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/v1/test/getcrumb")
        .with_body("mock-crumb")
        .create_async()
        .await;
    server
        .mock("GET", "/v10/finance/quoteSummary/AAPL")
        .match_query(Matcher::Any)
        .with_body(SUMMARY)
        .create_async()
        .await;
    let capture = Capture::default();
    let _guard = tracing::subscriber::set_default(capture.clone());
    let providers = Providers::builder()
        .endpoint(Provider::Yahoo, server.url())
        .build()
        .await
        .unwrap();
    let ticker = providers.ticker("AAPL").build().await.unwrap();
    ticker.quote::<Raw>().await.unwrap();

    let targets = capture.0.lock().unwrap();
    assert!(!targets.is_empty());
    for target in targets.iter() {
        assert!(target.starts_with("finance_query::"), "{target}");
        assert!(!target.starts_with("finance_query_"), "{target}");
    }
}
