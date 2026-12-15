# laravel-rust-jmespath

Rust port of [`mtdowling/jmespath.php`](https://github.com/jmespath/jmespath.php) for parsing and evaluating JMESPath queries against JSON documents in Rust and Laravel for Rust.

It supports the JMESPath specification plus JEP-18 `let` variable bindings, all 26 built-in functions, custom function registration, bounded AST caching, and resource limits for untrusted queries.

| If you want to... | Read |
| --- | --- |
| Install the crate and run your first query | [Getting started](getting-started.md) |
| Use projections, filters, `let` bindings, built-ins, and custom functions | [Queries and functions](queries.md) |
| Tune `Limits`, `JMESPATH_*` environment variables, and `JmesPathRule` | [Configuration and validation](configuration.md) |
| Copy complete task recipes for APIs, webhooks, and debugging | [Cookbook](cookbook.md) |
| Migrate from `mtdowling/jmespath.php` and check every difference | [Migrating from PHP](migrating-from-php.md) |
| Diagnose syntax, type, limit, and configuration errors | [Troubleshooting](troubleshooting.md) |
| Review trust boundaries and defenses for untrusted queries | [Security](security.md) |

Community package, not affiliated with Laravel.
