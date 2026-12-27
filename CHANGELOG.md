# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.4.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5).

### Migration from 0.3
Update your dependencies in `Cargo.toml`.
Before:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-jmespath = "0.3"
```

After:

```toml
[dependencies]
laravel-rust = "0.7"
laravel-rust-jmespath = "0.4"
```

If you use only `laravel-rust-jmespath-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-23

Requires `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The install commands and requirement lines in the README and the guides name the current versions.

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-jmespath = "0.2"
```

After:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-jmespath = "0.3"
```

If you use only `laravel-rust-jmespath-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).

### Migration from 0.1

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-jmespath = "0.1"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-jmespath = "0.2"
```

If you use only `laravel-rust-jmespath-core`, update it to `"0.2"`. The core crate remains independent of Laravel.

## [0.1.0] - 2026-12-15

Requires `laravel-rust` 0.3 for `laravel-rust-jmespath` (`laravel-rust-jmespath-core` is framework-free).

### Added

- Framework-free `laravel-rust-jmespath-core` crate porting `mtdowling/jmespath.php` 2.11.0: lexer, Pratt parser, AST interpreter, JEP-18 `let`/`$var` lexical scopes, all 26 built-in JMESPath functions, custom function registration via `FunctionRegistry`, bounded compiled-expression cache (`Runtime`), `DebugRuntime`, and JSON helper functions (`utils`).
- Resource limits (`Limits`) for untrusted queries: expression byte cap, token cap, parser/AST/evaluation depth caps with a hard native stack ceiling of 96, AST/literal node cap, evaluation step cap, intermediate and output node/byte caps, and a 2 MiB aggregate cache weight cap with off-lock eviction.
- Budget-aware JSON literal decoding resistant to `serde_json/raw_value` key smuggling, fail-closed finite numeric handling under `serde_json/arbitrary_precision`, and zero-allocation RFC 8259 grammar validation in `to_number`.
- Laravel for Rust 0.3 adapter crate (`laravel-rust-jmespath`) with `JmesPathConfig` (`JMESPATH_*` environment variables), `JmesPathServiceProvider`, shared `JmesPath` service, `JmesPathRule` validation rule, and runnable examples.
- Conformance suite of 223 PHP-generated fixtures (`mtdowling/jmespath.php` 2.11.0 on PHP 8.5), 892 official JMESPath compliance cases, 117 JEP-18 `letexpr.json` cases, security regression tests, two `cargo-fuzz` targets with corpora, threat model (`design/threat-model.md`), and full user documentation under `docs/`.
