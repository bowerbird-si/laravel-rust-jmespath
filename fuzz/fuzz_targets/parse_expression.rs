#![no_main]
#![forbid(unsafe_code)]

use laravel_rust_jmespath_core::{Expression, Lexer, Limits};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &str| {
    let limits = Limits::default()
        .with_max_expression_bytes(2_048)
        .with_max_tokens(160)
        .with_max_ast_depth(24)
        .with_max_ast_nodes(128)
        .with_max_output_bytes(512);
    let _ = Lexer::with_limits(limits).tokenize(input);
    let _ = Expression::compile_with_limits(input, limits);
});
