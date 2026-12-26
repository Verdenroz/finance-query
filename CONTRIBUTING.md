# Contributing to FinanceQuery

This document covers how to report issues, set up a development environment, and submit changes to FinanceQuery.

## Table of contents

- [Code of conduct](#code-of-conduct)
- [Reporting bugs](#reporting-bugs)
- [Reporting security vulnerabilities](#reporting-security-vulnerabilities)
- [Suggesting features](#suggesting-features)
- [Development setup](#development-setup)
- [Project layout](#project-layout)
- [Building and testing](#building-and-testing)
- [Working with soothfast](#working-with-soothfast)
- [Generated files](#generated-files)
- [Design principles](#design-principles)
- [Code style](#code-style)
- [Submitting a pull request](#submitting-a-pull-request)
- [Review and merge](#review-and-merge)
- [Commit message format](#commit-message-format)
- [Release process](#release-process)

## Code of conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). By participating you agree to abide by its terms. Report violations to harveytseng2@gmail.com.

## Reporting bugs

Before filing a bug, search [existing issues](https://github.com/Verdenroz/finance-query/issues) to avoid duplicates.

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) and include:

- The component affected: library, server (REST, GraphQL or WebSocket), or MCP server.
- The version: the `finance-query` entry in your `Cargo.lock`, or the hosted API you called.
- Steps to reproduce, including a minimal code example where possible.
- Actual vs. expected behavior.
- Rust version (`rustc --version`) and OS.

Bugs in the `fq` command-line tool belong in [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli/issues).

## Reporting security vulnerabilities

Do not open a public issue for security vulnerabilities. See [SECURITY.md](SECURITY.md) for the private disclosure process.

## Suggesting features

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) with the `enhancement` label. Describe:

- The problem you are trying to solve.
- Your proposed solution and any alternatives you considered.
- Whether you are willing to implement it (helps prioritize).

For a new provider, new public API surface, or an architectural change, open an issue for discussion before writing code. That avoids wasted effort if the direction does not fit the project. Bug fixes and small improvements can go straight to a pull request.

## Development setup

Prerequisites:

- Rust 1.99 or newer (the MSRV, checked in CI), installed via [rustup](https://rustup.rs/)
- Docker (optional, for testing the server image)

Clone and set up:

```bash
git clone https://github.com/Verdenroz/finance-query.git
cd finance-query
make install-dev
```

`make install-dev` adds `rustfmt` and `clippy`, installs [prek](https://github.com/j178/prek) and its git hooks, and builds the workspace. The hooks run `cargo fmt` on commit and `cargo clippy --workspace` on push. The `make` targets that use soothfast install the `cargo-soothfast` version pinned in `Cargo.lock` into `.tools/` on first use.

Unit tests need no API keys, and most providers need none either. The live-API tests and the server read these from the environment:

| Variable | Provider |
|----------|---------|
| `FMP_API_KEY` | Financial Modeling Prep |
| `MASSIVE_API_KEY` | Massive (`POLYGON_API_KEY` also works) |
| `ALPHAVANTAGE_API_KEY` | Alpha Vantage |
| `FRED_API_KEY` | FRED |
| `EDGAR_EMAIL` | SEC EDGAR (a contact email, which the SEC requires) |
| `BLS_API_KEY` | BLS (optional, raises the rate limit) |
| `OPENFIGI_API_KEY` | OpenFIGI (optional, raises the rate limit) |

## Project layout

The repository is a Rust workspace:

| Path | Contents |
|------|----------|
| `src/` | `finance-query`, the published crate: `Ticker`, `Tickers`, the `finance` functions and the default provider registry. |
| `crates/types/` | Shared public types (`Capability`, `Provider`, chart and indicator types). |
| `crates/base/` | The provider contract and dispatch, public models, the non-equity domains, streaming, feeds and risk. |
| `crates/<provider>/` | One crate per data source: its HTTP client, wire types, and the bridge that implements the capability traits. |
| `crates/backtesting/`, `crates/derive/` | The backtesting engine and the proc macros. |
| `server/` | The REST, WebSocket and GraphQL server. Not published. |
| `mcp/` | The MCP server (`fq-mcp`). Not published. |
| `sdks/` | Generated Python and TypeScript clients. |
| `v1/` | The legacy Python server. Not maintained. |

Users depend on `finance-query` alone. The other crates are published so that it can depend on them, and their names and paths stay out of the public API.

The [development guide](docs/development/contributing.md) walks through adding an endpoint and adding a provider.

## Building and testing

```bash
make help              # list all available targets
make fix               # auto-fix formatting and clippy issues
make test              # test what changed since master, skipping cached passes
make test FEATURES=fmp # the same, building only the features you touch
make test-all          # every package, still skipping cached passes
make test-network      # network integration tests only (live APIs, needs keys)
make serve             # run the server on :8000
make mcp               # run the MCP server over stdio
make docs              # serve the docs site at localhost:8080
```

`make test` is `cargo soothfast test`; [Working with soothfast](#working-with-soothfast) covers running it directly and the other checks. `make ci` runs a release build, every test and the full soothfast suite. CI runs all of it on every pull request, so there is no need to run it locally.

Or directly with Cargo:

```bash
cargo test -p finance-query --features full <name>            # one library test
cargo test -p finance-query --test it --features full <name>  # one integration test (tests/it/)
cargo test -p finance-query-yahoo <name>                      # one provider or base crate test (crates/)
cargo test -p finance-query-server <name>                     # one server test
cargo test --workspace --doc --features finance-query/full    # doctests
cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings  # CI form of lint
```

Test categories:

- Unit tests are fast, need no network, and run by default. Provider tests use `mockito` and fixtures in `tests/fixtures/`.
- Integration tests are marked `#[ignore = "requires network access"]`, make real API calls, and need the provider's environment variables.
- Doctests are `no_run` examples in the public API, compiled with `--features finance-query/full`.

The library has no default features, and most providers sit behind a feature named after them. Code behind a feature must build with that feature alone. CI checks each one with `cargo check -p finance-query --lib --features <feature>`.

## Working with soothfast

[soothfast](https://verdenroz.github.io/soothfast/) runs the checks in this repository: the tests, the compiled docs and the prose bound to code, the API spec gate, and the performance gate. CI runs all of them on every pull request and reports in one comment. Locally you usually need only `make test`, plus the docs command when you touch a Rust block in the docs.

Use the pinned CLI at `.tools/bin/cargo-soothfast`, which `make soothfast-cli` (and every soothfast `make` target) installs. A `cargo soothfast` installed some other way can be a different release and give different answers.

### Tests

`make test` runs `cargo soothfast test --features finance-query/full`. It builds and runs only the packages your change can reach from `master`, and skips any test binary whose code and inputs match a pass it has already stored, so a second run after a small edit is mostly skipped. `make test FEATURES=fmp,massive` narrows the build to the features you touch; keep the set the same between runs to avoid rebuilds.

Run it directly to pass cargo arguments through:

```bash
.tools/bin/cargo-soothfast soothfast test --features finance-query/full             # what make test runs
.tools/bin/cargo-soothfast soothfast test -p finance-query-edgar                    # one package
.tools/bin/cargo-soothfast soothfast test --features finance-query/full -- quote    # only tests whose name matches
.tools/bin/cargo-soothfast soothfast test --all --features finance-query/full       # every package, still cached
.tools/bin/cargo-soothfast soothfast test --no-cache --features finance-query/full  # ignore stored passes
```

Prefer it to `cargo test --workspace`, which builds and runs every crate whatever you changed.

### Docs

Every Rust block in `docs/library/*.md`, `docs/index.md` and `README.md` compiles as a generated test under `tests/soothfast_docs/`. After editing a block, or any edit that moves one to another line, regenerate them:

```bash
make soothfast-cli
.tools/bin/cargo-soothfast soothfast docs gen-tests -p finance-query
```

Some paragraphs are bound to the code they describe. When that code changes, CI reports the bind as stale. Read the paragraph, fix it if it no longer holds, and say so in the pull request. The maintainer accepts the bind, for example with a `/soothfast accept` comment, which makes soothfast-bot commit the accept to your branch. The bot ignores that comment from anyone without write access.

### Performance

The performance gate builds the benchmarks in `benches/soothfast.rs` and `server/benches/` at your branch and at its merge-base with `master`, and compares instruction counts under callgrind, which are the same on every run. Only the items whose executed code changed are measured. A benchmark can also carry a claim, such as `alloc = 0`, that fails the gate whenever it stops holding.

A pull request that claims a speedup backs it with numbers (design principle 3). Add or point to a benchmark item that exercises the change, then compare it against `master`. On Linux with `valgrind` installed:

```bash
.tools/bin/cargo-soothfast soothfast measure -p finance-query --features bench-gate --filter <item>
.tools/bin/cargo-soothfast soothfast gate -p finance-query --features bench-gate --against-ref origin/master --filter <item>
```

Put the result in the pull request. Without `valgrind`, leave it to the gate in CI, which posts the same comparison. A regression the change cannot avoid is the maintainer's call: explain in the pull request why the cost is worth it. Only the maintainer accepts a regression or a new baseline, so do not commit one yourself. A regression can be accepted with the same `/soothfast accept` comment.

### API specs

The OpenAPI, AsyncAPI and MCP tool specs are generated from the route manifests in `server/spec/routes.rs` and `mcp/spec/`, which must match the real handlers and tools. A new or changed endpoint or tool updates its manifest entry in the same pull request; the specs themselves are regenerated after merge.

The spec gate compares those specs with `master`. A removed endpoint, a renamed field or a narrowed type is reported as breaking and fails until it is acknowledged at release, so mark such a pull request with `!` in its title and describe the change under Breaking Changes.

### The pull request comment

soothfast posts one comment on every pull request and updates it on each push. It reports the tests, the performance gate, the docs checks and the spec gate. A failure comes with a triage section naming what to fix; fix only what it names and push again.

## Generated files

Some files are generated from the code. What to do with them depends on whether CI compares them on your pull request.

Never edit these by hand, and do not regenerate them in a pull request. A bot regenerates and commits them after merge:

- `server/openapi.yaml` and `server/asyncapi.yaml`
- `mcp/mcp-tools.json`
- everything under `sdks/`
- `CHANGELOG.md`
- captured example output in the docs

Regenerate these when your change affects them. CI compares them byte for byte:

- `server/schema.graphql`, after changing a GraphQL type or resolver:

  ```bash
  cargo run --example dump_graphql_schema -p finance-query-server > server/schema.graphql
  ```

- `tests/soothfast_docs/`, after editing a Rust block in `docs/library/*.md`, `docs/index.md` or `README.md`, or after any edit that moves such a block to another line. See [Docs](#docs) for the command.

Leave `soothfast.lock`, `soothfast.lock.d/`, `server/probes.lock` and `.soothfast/` alone. The maintainer updates them.

## Design principles

Every change is weighed on developer experience and maintainability. When they conflict, these rules decide, in order:

1. The user-facing API comes first. Users depend on `finance-query` alone. Paths, feature flags and behavior stay stable within a major version, and internal crates are never part of the public surface.
2. Everyday changes stay simple. Adding a field, a provider, or a feature should touch as few files as it does today. A change that makes this harder needs a measured benefit to justify it.
3. Claimed gains are measured. Compile-time, performance, and maintainability improvements are backed by numbers (`cargo build --timings`, soothfast claims and gates).

## Code style

- Run `cargo fmt --all` before committing. CI enforces formatting.
- Run `cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings`. All warnings are errors in CI. The `prek` pre-push hook runs a narrower `cargo clippy --workspace` with no features, so passing it does not mean CI passes.
- Public items need doc comments (`///`). CI checks that every public item has one.
- No `unwrap()` or `expect()` in library code outside of tests; use `?` and `FinanceError`.
- Public models serialize with camelCase field names. Renaming a model field also means renaming it in its GraphQL type in `server/src/graphql/types/`.
- Docs prose is plain reference text: no em dashes, bold labels or emoji.
- Prefer small, focused commits. One logical change per commit.

## Submitting a pull request

1. Fork the repository and create a branch from `master`:
   ```bash
   git checkout -b fix/my-fix
   ```
2. Make your changes, including tests for any new behavior.
3. Run `make test` and the CI form of clippy, and regenerate any [generated files](#generated-files) CI compares.
4. Push your branch and open a pull request against `master`.
5. Title it in the [commit message format](#commit-message-format). Pull requests are squash-merged, so the title becomes the commit on `master` and its changelog entry.
6. Fill in the template: what changed, why, and how you tested it.

PRs that add features or fix bugs should include tests. PRs that only touch documentation or CI do not need new tests.

Mark a change that breaks the library's public API, the REST, GraphQL or WebSocket API, or the MCP tools with `!` in the title (`fix(error)!: ...`), and describe what a user has to change under Breaking Changes in the template. Do not edit `CHANGELOG.md` or any version number. The changelog is generated from merged titles, and versions are set at release.

## Review and merge

The maintainer reviews every pull request and lands it once it is approved and the soothfast comment is green.

Pull requests from forks run only on GitHub-hosted runners and get no repository secrets.

## Commit message format

```
<type>(<optional scope>)<optional !>: <short description>

<optional body: the why, not the what>
```

Types: `feat`, `fix`, `refactor`, `docs`, `test`, `chore`, `perf`, `ci`, `security`

The scope is the provider, crate or area the change is about (`edgar`, `server`, `backtesting`). `!` marks a breaking change.

Examples:
```
fix(alphavantage): report a missing transcript as not found
fix(edgar): pick a text exhibit for an 8-K press release
refactor!: type PastQuarterlyReturns entries as QuarterlyReturn
security: pin GitHub Actions to commit SHAs
```

## Release process

Releases are managed by the project maintainer. If you believe a bug fix warrants a release, comment on the relevant issue.

Library releases follow semver. The maintainer tags a release, and CI publishes the crates from the tag. The Python SDK is published by running the SDK Publish workflow by hand. The `fq` CLI lives in its own repository, [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli), and is released there.
