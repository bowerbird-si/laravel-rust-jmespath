# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
`mtdowling/jmespath.php` 2.11.0 and writes self-contained JSON fixtures to `fixtures/`. Both the Rust
port (`laravel-rust-jmespath`) and the Go port (`laravel-go-jmespath`, via `kit parity sync`) compare
their output against these fixtures.

```text
conformance/
├── cases/       synthetic input cases, grouped by area, each with a stable id
├── php/         Composer project pinning mtdowling/jmespath.php 2.11.0
├── fixtures/    PHP's self-contained output fixtures plus manifest.json
└── generate.sh  regeneration command named in parity.toml
```

## Fixture count rule

`[fixtures] count` in `parity.toml` equals `total_cases` in `conformance/fixtures/manifest.json`:
the sum of entries in the `cases` array across every group fixture file (`expressions.json`,
`functions.json`, `let.json`, `lexer_parser.json`, and `utils.json`).

## Fixture format (`format_version = 1`)

Each group file holds a `generated_by` provenance header, the `group` name, and a `cases` list. Each
case carries its `id`, `fn` (`search`, `tokenize`, `type`, `is_truthy`, `is_array`, `is_object`,
`is_equal`, `slice`, or `debug`), its inputs (`expression`, `data`, `value`, `a`, `b`, `start`,
`stop`, `step`), and PHP's result under `out`:

- Success: `{"ok": true, "result": ...}` (or `"tokens"`, `"type"`, `"sections"` for non-search fns).
- Failure: `{"ok": false, "error_kind": "syntax" | "runtime", "error_message": "..."}`.

## Regenerating

Regenerate in the pinned image (`[environment] image` in `parity.toml`), then compare:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

Never edit a fixture by hand.
