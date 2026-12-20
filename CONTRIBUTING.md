# Contributing to FinanceQuery

This document covers how to report issues, set up a development environment, and submit changes to FinanceQuery.

## Table of contents

- [Code of conduct](#code-of-conduct)
- [Reporting bugs](#reporting-bugs)
- [Reporting security vulnerabilities](#reporting-security-vulnerabilities)
- [Suggesting features](#suggesting-features)
- [Development setup](#development-setup)
- [Building and testing](#building-and-testing)
- [Design principles](#design-principles)
- [Code style](#code-style)
- [Submitting a pull request](#submitting-a-pull-request)
- [Commit message format](#commit-message-format)
- [Release process](#release-process)

## Code of conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). By participating you agree to abide by its terms. Report violations to harveytseng2@gmail.com.

## Reporting bugs

Before filing a bug, search [existing issues](https://github.com/Verdenroz/finance-query/issues) to avoid duplicates.

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) and include:

- The component affected (library / server / CLI / MCP server).
- The version (`cargo metadata`, `fq --version`, or the crate version from `Cargo.toml`).
- Steps to reproduce, including a minimal code example where possible.
- Actual vs. expected behavior.
- Rust version (`rustc --version`) and OS.

## Reporting security vulnerabilities

Do not open a public issue for security vulnerabilities. See [SECURITY.md](SECURITY.md) for the private disclosure process.

## Suggesting features

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) with the `enhancement` label. Describe:

- The problem you are trying to solve.
- Your proposed solution and any alternatives you considered.
- Whether you are willing to implement it (helps prioritize).

For large changes (new providers, new public API surface, architectural shifts), open an issue for discussion before writing code. That avoids wasted effort if the direction does not fit the project.

## Development setup

Prerequisites:

- Rust stable toolchain, 1.99 or newer, installed via [rustup](https://rustup.rs/)
- `cargo` (comes with Rust)
- Docker (optional, for testing the server image)

Clone and build:

```bash
git clone https://github.com/Verdenroz/finance-query.git
cd finance-query
cargo build
```

Optional API keys (set in your shell environment for integration tests):

| Variable | Provider |
|----------|---------|
| `FMP_API_KEY` | Financial Modeling Prep |
| `MASSIVE_API_KEY` | Massive |
| `ALPHAVANTAGE_API_KEY` | Alpha Vantage |
| `FRED_API_KEY` | FRED |
| `EDGAR_EMAIL` | SEC EDGAR (any valid email) |

Yahoo Finance and CoinGecko require no keys.

## Building and testing

```bash
make help              # list all available targets
prek                   # fmt on commit, clippy --workspace (no features) on push
make fix               # auto-fix formatting and clippy issues
make test              # test what changed since master, skipping cached passes
make test FEATURES=fmp # the same, building only the features you touch
make test-all          # every package, still skipping cached passes
make test-network      # network integration tests only (live APIs)
make ci                # everything CI checks, including the cargo-deny audit
make docs-pages        # regenerate the derived docs pages
make docs              # serve the docs site (cargo soothfast) at localhost:8080
```

Or directly with Cargo:

```bash
cargo test -p finance-query --features full <name>            # one library test
cargo test -p finance-query --test it --features full <name>  # one integration test (tests/it/)
cargo test -p finance-query-yahoo <name>                      # one provider or base crate test (crates/)
cargo test -p finance-query-server <name>                     # one server test
cargo test --workspace --doc --features finance-query/full  # doctests
cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings  # CI form of lint
```

Test categories:

- Unit tests are fast, need no network, and run by default.
- Integration tests are marked `#[ignore = "requires network access"]`, make real API calls, and require provider env vars.
- Doctests are `no_run` examples in the public API, compiled with `--features finance-query/full`.

All tests must pass before a PR is merged.

## Design principles

Every change is weighed on developer experience and maintainability. When they conflict, these rules decide, in order:

1. The user-facing API comes first. Users depend on `finance-query` alone. Paths, feature flags and behavior stay stable within a major version, and internal crates are never part of the public surface.
2. Everyday changes stay simple. Adding a field, a provider, or a feature should touch as few files as it does today. A change that makes this harder needs a measured benefit to justify it.
3. Claimed gains are measured. Compile-time, performance, and maintainability improvements are backed by numbers (`cargo build --timings`, soothfast claims and gates).

## Code style

- Run `cargo fmt --all` before committing. CI enforces formatting.
- Run `cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings`. All warnings are errors in CI. The `prek` pre-push hook runs a narrower `cargo clippy --workspace` with no features, so passing it does not mean CI passes.
- Public API items must have doc comments (`///`). See existing items for tone and style.
- Every `rust` code block in `docs/library/*.md`, `docs/index.md` and `README.md` is compiled by a generated test in `tests/soothfast_docs/`. After editing Rust blocks, or moving their line numbers, run `cargo soothfast docs gen-tests -p finance-query`.
- No `unwrap()` or `expect()` in library code outside of tests; use `?` and `FinanceError`.
- Prefer small, focused commits. One logical change per commit.

## Submitting a pull request

1. Fork the repository and create a branch from `master`:
   ```bash
   git checkout -b feat/my-feature
   ```
2. Make your changes, including tests for any new behavior.
3. Run `prek` and `make test` locally. Fix any issues.
4. Push your branch and open a PR against `master`.
5. Fill in the PR description: what changed, why, and how you tested it.
6. Address any review comments. All CI checks must pass before merge.

PRs that add features or fix bugs should include tests. PRs that only touch documentation or CI do not require new tests.

For the `finance-query` library, breaking API changes require a semver major bump and a CHANGELOG entry. Discuss breaking changes in an issue first.

## Commit message format

```
<type>: <short description>

<optional body: the why, not the what>
```

Types: `feat`, `fix`, `refactor`, `docs`, `test`, `chore`, `perf`, `ci`, `security`

Examples:
```
feat: add Massive chart adapter
fix: handle empty response from Yahoo fundamentals endpoint
security: pin GitHub Actions to commit SHAs
```

## Release process

Releases are managed by the project maintainer. If you believe a bug fix warrants a release, comment on the relevant issue.

Library releases (`finance-query` crate) follow semver and are published automatically via CI when a version tag is pushed. A crate that is new to crates.io cannot take its first publish from CI's trusted publishing, so the maintainer publishes it once by hand from the release commit before tagging, with a short-lived crates.io token scoped to publish-new on `finance-query-*` in `CARGO_REGISTRY_TOKEN`: `make publish-crates DRY_RUN=1`, then `make publish-crates`. Then add the GitHub trusted publisher on crates.io (workflow `publish.yml`, environment `release`), turn on required trusted publishing for the crate, and revoke the token. The repository holds no crates.io token; every CI publish uses trusted publishing. The script skips versions already on crates.io and waits out the new-crate rate limit (five at once, then one every ten minutes), and the tag workflow publishes whatever is left. The `fq` CLI lives in its own repository, [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli), and is released there.
