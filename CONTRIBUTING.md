# Contributing to FinanceQuery

Thank you for your interest in contributing to FinanceQuery. This document covers everything you need to get started.

## Table of Contents

- [Code of Conduct](#code-of-conduct)
- [Reporting Bugs](#reporting-bugs)
- [Reporting Security Vulnerabilities](#reporting-security-vulnerabilities)
- [Suggesting Features](#suggesting-features)
- [Development Setup](#development-setup)
- [Building and Testing](#building-and-testing)
- [Design Principles](#design-principles)
- [Code Style](#code-style)
- [Submitting a Pull Request](#submitting-a-pull-request)
- [Commit Message Format](#commit-message-format)
- [Release Process](#release-process)

---

## Code of Conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). By participating you agree to abide by its terms. Report violations to **harveytseng2@gmail.com**.

---

## Reporting Bugs

Before filing a bug, search [existing issues](https://github.com/Verdenroz/finance-query/issues) to avoid duplicates.

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) and include:

- The component affected (library / server / CLI / MCP server).
- The version (`cargo metadata`, `fq --version`, or the crate version from `Cargo.toml`).
- Steps to reproduce, including a minimal code example where possible.
- Actual vs. expected behavior.
- Rust version (`rustc --version`) and OS.

---

## Reporting Security Vulnerabilities

**Do not open a public issue for security vulnerabilities.** See [SECURITY.md](SECURITY.md) for the private disclosure process.

---

## Suggesting Features

Open a [new issue](https://github.com/Verdenroz/finance-query/issues/new/choose) with the `enhancement` label. Describe:

- The problem you are trying to solve.
- Your proposed solution and any alternatives you considered.
- Whether you are willing to implement it (helps prioritize).

For large changes (new providers, new public API surface, architectural shifts), open an issue for discussion before writing code — this avoids wasted effort if the direction does not fit the project.

---

## Development Setup

**Prerequisites:**

- Rust stable toolchain — install via [rustup](https://rustup.rs/)
- `cargo` (comes with Rust)
- Docker (optional, for testing the server image)

**Clone and build:**

```bash
git clone https://github.com/Verdenroz/finance-query.git
cd finance-query
cargo build
```

**Optional API keys** (set in your shell environment for integration tests):

| Variable | Provider |
|----------|---------|
| `FMP_API_KEY` | Financial Modeling Prep |
| `POLYGON_API_KEY` | Polygon.io |
| `ALPHAVANTAGE_API_KEY` | Alpha Vantage |
| `FRED_API_KEY` | FRED |
| `EDGAR_EMAIL` | SEC EDGAR (any valid email) |

Yahoo Finance and CoinGecko require no keys.

---

## Building and Testing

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
cargo test -p finance-query                      # library unit tests
cargo test -- --ignored                          # network integration tests
cargo test --workspace --doc --features finance-query/full  # doctests
cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings  # CI form of lint
```

**Test categories:**

- **Unit tests** — fast, no network, run by default.
- **Integration tests** — marked `#[ignore = "requires network access"]`, make real API calls, require provider env vars.
- **Doctests** — `no_run` examples in the public API; compiled with `--features finance-query/full`.

All tests must pass before a PR is merged.

---

## Design Principles

Developer experience and maintainability are the two goals every change is weighed against. When they conflict, these rules decide, in order:

1. **The user-facing API comes first.** Users depend on `finance-query` alone. Paths, feature flags and behavior stay stable within a major version, and internal crates are never part of the public surface.
2. **Everyday changes stay simple.** Adding a field, a provider, or a feature should touch as few files as it does today. A change that makes this harder needs a measured benefit to justify it.
3. **Claimed gains are measured.** Compile-time, performance, and maintainability improvements are backed by numbers (`cargo build --timings`, soothfast claims and gates), not estimates.

---

## Code Style

- Run `cargo fmt --all` before committing. CI enforces formatting.
- Run `cargo clippy --workspace --all-targets --features finance-query/full -- -D warnings`. All warnings are errors in CI. The `prek` pre-push hook runs a narrower `cargo clippy --workspace` with no features, so passing it does not mean CI passes.
- Public API items must have doc comments (`///`). See existing items for tone and style.
- Every `rust` code block in `docs/library/*.md` is compiled by a generated test in `tests/soothfast_docs/`. After editing Rust blocks, run `cargo soothfast docs gen-tests -p finance-query`.
- No `unwrap()` or `expect()` in library code outside of tests — use `?` and `FinanceError`.
- Prefer small, focused commits. One logical change per commit.

---

## Submitting a Pull Request

1. **Fork** the repository and create a branch from `master`:
   ```bash
   git checkout -b feat/my-feature
   ```
2. Make your changes, including tests for any new behaviour.
3. Run `prek` and `make test` locally. Fix any issues.
4. Push your branch and open a PR against `master`.
5. Fill in the PR description: what changed, why, and how you tested it.
6. Address any review comments. All CI checks must pass before merge.

PRs that add features or fix bugs should include tests. PRs that only touch documentation or CI do not require new tests.

For the `finance-query` library, breaking API changes require a semver major bump and a CHANGELOG entry. Discuss breaking changes in an issue first.

---

## Commit Message Format

```
<type>: <short description>

<optional body — explain the why, not the what>
```

Types: `feat`, `fix`, `refactor`, `docs`, `test`, `chore`, `perf`, `ci`, `security`

Examples:
```
feat: add Polygon.io chart adapter
fix: handle empty response from Yahoo fundamentals endpoint
security: pin GitHub Actions to commit SHAs
```

---

## Release Process

Releases are managed by the project maintainer. If you believe a bug fix warrants a release, comment on the relevant issue.

Library releases (`finance-query` crate) follow semver and are published automatically via CI when a version tag is pushed. A crate that is new to crates.io cannot take its first publish from CI's trusted publishing, so the maintainer publishes it once by hand from the release commit before tagging: `make publish-crates DRY_RUN=1`, then `make publish-crates`. The script skips versions already on crates.io and waits out the new-crate rate limit (five at once, then one every ten minutes), and the tag workflow publishes whatever is left. The `fq` CLI lives in its own repository, [Verdenroz/fq-cli](https://github.com/Verdenroz/fq-cli), and is released there.
