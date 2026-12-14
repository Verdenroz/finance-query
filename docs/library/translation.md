# Translations

!!! abstract "Cargo Docs"
    [docs.rs/finance-query: translation](https://docs.rs/finance-query/latest/finance_query/translation/index.html)

!!! info "Feature flag required"
    ```toml
    finance-query = { version = "...", features = ["translation"] }
    ```
    Add `translation-offline` for the fully local machine-translation backend
    (compiles CTranslate2 from source, which requires `cmake` and a C++ toolchain).

Yahoo Finance returns natural-language fields (company summaries, sector names, news titles) in English regardless of the `lang`/`region` request parameters. The `translation` module post-processes responses into a target language you request explicitly with `.translate_to()` on the `Ticker` and `Tickers` builders. Enabling the feature alone translates nothing, and `.lang()` stays a provider request hint.

Only human-readable fields are translated: names, sector/industry display strings, business summaries, news titles, officer titles, transcripts. Symbols, codes, URLs, and numbers are never touched.

## Translation tiers

1. Built-in dictionary (always available with `translation`): exact translations for the finite vocabulary of sector names, security types, and officer titles in 11 languages (German, Spanish, French, Italian, Portuguese, Dutch, Japanese, Korean, Simplified Chinese, Traditional Chinese, Russian). Lookups are deterministic and add no latency.
2. Machine translation backend for free-form text (business summaries, news titles), with process-wide memoization:
    - `translation-offline`: fully local opus-mt bilingual models (~48 languages, no API key); a small per-language model (~80 to 210 MB) is downloaded on first use and cached
    - or a custom backend registered via `set_backend`

Without any backend, free-form fields are left in English while dictionary terms are still translated, so enabling `translation` alone never breaks responses.

## Via Ticker

Request a target language on the builder with `.translate_to()`:

```rust no_run feature=translation
use finance_query::Ticker;
use finance_query::translation::Lang;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ticker = Ticker::builder("7203.T")
        .translate_to(Lang::parse("ja")?)
        .build()
        .await?;
    let quote = ticker.quote::<finance_query::format::Raw>().await?;
    // quote.sector_display / long_business_summary are now Japanese.
    Ok(())
}
```

Batch tickers work the same way:

```rust no_run feature=translation
use finance_query::Tickers;
use finance_query::translation::Lang;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tickers = Tickers::builder(["AAPL", "NVDA"])
        .translate_to(Lang::parse("de")?)
        .build()
        .await?;
    let news = tickers.news().await?; // titles translated to German
    Ok(())
}
```

Quote and news accessors translate their text fields. When translation fails (for example, the backend returns an error), the accessor returns that error instead of untranslated text. An English target is a no-op.

## Via Providers

Handles created from `Providers` take `.translate_to()` the same way. The language set on `ProvidersBuilder` with `.lang()` or `.region()` is inherited as the provider request hint and does not translate:

```rust no_run feature=translation
use finance_query::translation::Lang;
use finance_query::{Capability, Provider, Providers};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let providers = Providers::builder()
        .route(Capability::QUOTE, [Provider::Yahoo])
        .build().await?;

    let ticker = providers
        .ticker("7203.T")
        .translate_to(Lang::parse("ja")?)
        .build()
        .await?;
    let quote = ticker.quote::<finance_query::format::Raw>().await?; // Japanese
    Ok(())
}
```

## Standalone values

Results from `finance::*` functions can be translated explicitly:

```rust no_run feature=translation
use finance_query::{SearchOptions, finance, translation};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut results = finance::search("toyota", &SearchOptions::default()).await?;
    translation::translate(&mut results, "ja").await?;
    Ok(())
}
```

`translate` accepts any type implementing the `Translatable` trait. All text-bearing response models implement it, and `Vec<T>` / `Option<T>` compose.

<!-- soothfast:bind finance_query::translation::translate_texts -->
Batches of raw English strings go through `translate_texts`, which applies the
dictionary, the memo cache, and the active backend in that order, preserving
input order. Dictionary-tier terms translate with no backend configured and no
network, so this example runs as a real test:

```rust feature=translation covers=finance_query::translation::translate_texts
use finance_query::translation::{self, Lang};

#[tokio::main]
async fn main() {
    let lang = Lang::parse("es").unwrap();
    let translated = translation::translate_texts(
        ["Technology", "Healthcare", "Chief Executive Officer"],
        &lang,
    )
    .await
    .unwrap();
    assert_eq!(translated, ["Tecnología", "Salud", "Director ejecutivo"]);
}
```
<!-- /soothfast:bind -->

<!-- soothfast:claim finance_query::translate_dictionary.perfcnt.instructions < 24000 -->
- Dictionary-tier translation of a batch of UI strings (8 mixed texts into
  Spanish) costs under 24 thousand
  CPU instructions, cheap enough to run on every response.

## Language tags

<!-- soothfast:bind finance_query::translation::Lang -->
Targets are BCP 47 language tags, parsed and normalized by `Lang`. This
example runs as a real test:

```rust capture-output feature=translation covers=finance_query::translation::Lang
use finance_query::translation::Lang;

let lang = Lang::parse("zh-TW").unwrap();
assert_eq!(lang.code(), "zh-Hant"); // region implies Traditional script
assert!(!lang.is_english());

assert!(Lang::parse("en-US").unwrap().is_english()); // English → translation is a no-op
assert_eq!(Lang::parse("pt_BR").unwrap().code(), "pt"); // underscores accepted

println!(
    "zh-TW -> code={:?} is_english={}",
    lang.code(),
    lang.is_english()
);
println!("pt_BR -> code={:?}", Lang::parse("pt_BR").unwrap().code());
```

```text soothfast-output
zh-TW -> code="zh-Hant" is_english=false
pt_BR -> code="pt"
```

English targets are always a no-op; structurally invalid tags return an error.
<!-- /soothfast:bind -->

## Offline backend

The `translation-offline` feature bundles a fully local CPU backend built on
opus-mt bilingual models (one English-to-target model per language) run through
CTranslate2 with int8 weights. Models are distributed as Argos Translate
packages, the same models LibreTranslate uses:

- A small per-language package (~80 to 210 MB: a CTranslate2 model directory plus a
  SentencePiece tokenizer) is downloaded from the Argos package server on first
  use of that language and cached; every subsequent run is fully offline. No API
  key is required.
- The cache root is `$FINANCE_QUERY_TRANSLATION_CACHE`, falling back to
  `$HF_HOME/argos`, then `~/.cache/huggingface/argos`, which reuses the same
  persistent volume as other cached model data.
- Intra-op threads per model default to `min(cores, 8)`; override with
  `FINANCE_QUERY_TRANSLATION_THREADS`.
- Models load lazily on the first request for each language. Servers and CLIs can
  instead warm a set up front (avoiding the one-time load on the first translated
  request) by listing primary subtags in `FINANCE_QUERY_TRANSLATION_PRELOAD`
  (e.g. `es,ja,de`) and calling `translation::preload`:

```rust no_run feature=translation-offline
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    finance_query::translation::preload().await?;
    Ok(())
}
```

### Language coverage

The offline backend covers ~48 languages: the major world languages with a
published opus-mt package (Simplified and Traditional Chinese are distinct
packages). This is narrower than a single massively multilingual model, but
per-language bilingual models are an order of magnitude smaller
and give far tighter cross-language latency parity than one shared decoder.

A target language with no package does not fail the
response: free-form text stays English while the built-in dictionary tier still
applies (sector names, security types, officer titles in its 11 languages).
Only an explicit standalone `translate()` call to an unsupported language returns
the "not supported by the offline translation model" error.

### Performance

Inference runs on the CPU (int8, oneDNN). Each model call sorts its sentences by
length and batches them by token budget, so latency tracks real output tokens
rather than padding, which keeps the spread between languages tight. On a modern
8-core machine a typical response payload (~20 news titles plus a couple of
multi-sentence business summaries) translates in roughly 2 to 3 seconds cold;
memoization makes repeated fields free within a process.

Two characteristics come from the model set and cannot be tuned away:

- The spread is bounded by model size. German and Russian sit at the slow end
  because their opus-mt decoders are the largest in the index (~160 to 210 MB
  vs ~80 MB for the smallest); there is no smaller published conversion to swap
  in. All languages otherwise share the same int8 dnnl GEMM path.
- CTranslate2 (`ct2rs`) runs somewhat slower than the reference Python
  CTranslate2 for the same model, a property of the vendored native build's GEMM
  backend rather than this crate.

Earnings transcripts are the deliberate exception: a full call transcript is
hundreds of kilobytes of prose and takes tens of seconds to translate, and the
`/transcripts/{symbol}/all` server endpoint translates every transcript it
returns. The server caches translated transcripts for 7 days (transcripts are
immutable), so the cost is paid once per symbol/quarter/language. If you need
guaranteed-fast transcript responses, request them in English and translate
client-side, or warm the cache ahead of time.

## Custom backend

Plug any translation engine (e.g. a hosted API) by implementing `TranslationBackend` (requires the [`async-trait`](https://crates.io/crates/async-trait) crate) and registering it process-wide. A custom backend takes precedence over the built-in offline backend:

```rust capture-output feature=translation covers=finance_query::translation::TranslationBackend
use finance_query::translation::{self, Lang, TranslationBackend};
use std::sync::Arc;

struct MyBackend;

#[async_trait::async_trait]
impl TranslationBackend for MyBackend {
    fn id(&self) -> &'static str {
        "my-backend"
    }

    async fn translate_batch(
        &self,
        texts: &[String],
        target: &Lang,
    ) -> finance_query::Result<Vec<String>> {
        // Call your translation service; return one string per input, in order.
        let _ = target;
        Ok(texts.to_vec())
    }
}

#[tokio::main]
async fn main() {
    translation::set_backend(Arc::new(MyBackend));

    // Not in the built-in dictionary, so this routes to the custom backend,
    // which just echoes its input back unchanged.
    let lang = Lang::parse("es").unwrap();
    let translated = translation::translate_texts(["Quantum flux capacitor"], &lang)
        .await
        .unwrap();
    println!("{:?}", translated);
}
```

```text soothfast-output
["Quantum flux capacitor"]
```

<!-- soothfast:bind finance_query::translation::TranslationBackend -->
Inputs are English and may contain multiple sentences; implementations must return one translated string per input, preserving order. Results are memoized process-wide, so repeated fields (e.g. the same sector name across symbols) hit the backend only once.
<!-- /soothfast:bind -->

## Server, CLI & MCP

The other finance-query frontends use the same pipeline:

- HTTP server: `lang` query parameter (e.g. `/v2/quote/AAPL?lang=ja`), falling back to the `Accept-Language` header; cache keys are language-qualified.
- CLI: global `--lang` flag or `FQ_LANG` env var (e.g. `fq quote 7203.T --lang ja`).
- MCP server: optional `lang` parameter on text-bearing tools (`get_quote`, `get_news`, `search`, ...).

## Next steps

- [Ticker API](ticker.md): Full Ticker method reference
- [Batch Tickers](tickers.md): Multi-symbol operations
- [Configuration](configuration.md): Builder knobs including `.lang()`, `.region()` and `.translate_to()`
