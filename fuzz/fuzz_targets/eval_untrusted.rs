#![no_main]
#![forbid(unsafe_code)]

use laravel_rust_jmespath_core::{Expression, Limits};
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};

fuzz_target!(|input: &[u8]| {
    let split = input.iter().position(|byte| *byte == b'\n');
    let (query, document) = match split {
        Some(index) => (&input[..index], &input[index + 1..]),
        None => (input, &[][..]),
    };
    let Ok(query) = std::str::from_utf8(query) else {
        return;
    };
    let limits = Limits::default()
        .with_max_expression_bytes(2_048)
        .with_max_tokens(160)
        .with_max_ast_depth(24)
        .with_max_ast_nodes(128)
        .with_max_eval_depth(24)
        .with_max_eval_steps(500)
        .with_max_output_values(128)
        .with_max_output_bytes(512);
    let Ok(expression) = Expression::compile_with_limits(query, limits) else {
        return;
    };
    let fixed = json!({
        "items": [{"id": 2, "tag": "é"}, {"id": 1, "tag": "x"}, {"id": 4, "tag": null}],
        "matrix": [[1, 2], [], [3, [4]]],
        "lookup": {"first": 1, "second": [null, true]},
        "label": "é☃",
    });
    let _ = expression.search(&fixed);
    if document.len() <= 4_096
        && let Ok(data) = serde_json::from_slice::<Value>(document)
    {
        let _ = expression.search(&data);
    }
});
