//! Boundary and adversarial tests for untrusted queries.

use std::sync::Arc;
use std::thread;

use laravel_rust_jmespath_core::{
    Expression, JmesPathError, Lexer, LimitKind, Limits, Runtime, is_equal, is_equal_bounded, search,
    search_with_limits, slice_array, slice_str,
};
use serde_json::{Value, json};

fn assert_limit<T: std::fmt::Debug>(result: Result<T, JmesPathError>, limit: LimitKind, max: usize) {
    let Err(error) = result else {
        panic!("expected {limit:?} exhaustion, got {result:?}");
    };
    assert_eq!(error, JmesPathError::LimitExceeded { limit, max });
}

#[test]
fn expression_bytes_checked_before_lexing() {
    let limits = Limits::default().with_max_expression_bytes(3).with_max_tokens(0);
    assert_limit(
        Lexer::with_limits(limits).tokenize("'é'"),
        LimitKind::ExpressionBytes,
        3,
    );
    assert_limit(
        Expression::compile_with_limits("'é'", limits),
        LimitKind::ExpressionBytes,
        3,
    );
    let limits = limits.with_max_tokens(2);
    assert!(Expression::compile_with_limits("'a'", limits).is_ok());
}

#[test]
fn token_limit_counts_eof() {
    let limits = Limits::default().with_max_tokens(3);
    assert_limit(
        Expression::compile_with_limits("a.b", limits),
        LimitKind::Tokens,
        3,
    );
    assert_eq!(
        Lexer::with_limits(limits.with_max_tokens(4))
            .tokenize("a.b")
            .unwrap()
            .len(),
        4
    );
}

#[test]
fn ast_depth_limits_parser_and_tree_height() {
    let limits = Limits::default().with_max_ast_depth(8);
    for expression in [
        format!("{}a{}", "(".repeat(200), ")".repeat(200)),
        format!("{}a", "!".repeat(200)),
        format!("{}a", "let $x = a in ".repeat(200)),
        format!("a{}", ".a".repeat(200)),
        format!("`{}0{}`", "[".repeat(200), "]".repeat(200)),
        format!("`{}0{}`", "{\"a\":".repeat(200), "}".repeat(200)),
    ] {
        assert_limit(
            Expression::compile_with_limits(&expression, limits),
            LimitKind::AstDepth,
            8,
        );
    }
    assert!(Expression::compile_with_limits("(((((((a)))))))", limits).is_ok());
}

#[test]
fn configured_depth_cannot_remove_stack_ceiling() {
    let limits = Limits::default()
        .with_max_ast_depth(usize::MAX)
        .with_max_eval_depth(usize::MAX);
    let query = format!("{}@", "!".repeat(300));
    assert_limit(
        Expression::compile_with_limits(&query, limits),
        LimitKind::AstDepth,
        96,
    );
    let query = format!("{}@", "!".repeat(95));
    assert!(search_with_limits(&query, &Value::Null, limits).is_ok());
}

#[test]
fn ast_nodes_include_json_literal_values() {
    let limits = Limits::default().with_max_ast_nodes(5);
    for expression in ["[a,b,c,d,e]", "`[1,2,3,4,5]`", "[`[1,2]`, `[3,4]`]"] {
        assert_limit(
            Expression::compile_with_limits(expression, limits),
            LimitKind::AstNodes,
            5,
        );
    }
    assert!(Expression::compile_with_limits("`{\"a\":[1,2],\"b\":3}`", limits).is_ok());
}

#[test]
fn literal_budgets_include_aggregate_bytes_and_nested_ast_depth() {
    assert_limit(
        Expression::compile_with_limits(r#"`["abc","def"]`"#, Limits::default().with_max_output_bytes(12)),
        LimitKind::OutputBytes,
        12,
    );
    assert_limit(
        Expression::compile_with_limits("!`[0]`", Limits::default().with_max_ast_depth(2)),
        LimitKind::AstDepth,
        2,
    );
    let limits = Limits::default().with_max_ast_depth(usize::MAX);
    let at_ceiling = format!("`{}0{}`", "[".repeat(95), "]".repeat(95));
    assert!(Expression::compile_with_limits(&at_ceiling, limits).is_ok());
    let over_ceiling = format!("`{}0{}`", "[".repeat(96), "]".repeat(96));
    assert_limit(
        Expression::compile_with_limits(&over_ceiling, limits),
        LimitKind::AstDepth,
        96,
    );
}

#[test]
fn eval_depth_bounds_ast_and_dynamic_expression_references() {
    let limits = Limits::default().with_max_eval_depth(5);
    let expression = Expression::compile("!!!!!!!@").unwrap();
    assert_limit(
        expression.search_with_limits(&Value::Null, limits),
        LimitKind::EvalDepth,
        5,
    );
    let expression = "let $f = &map(f, [@]) in {f: $f} | map(f, [@])";
    assert_limit(
        search_with_limits(expression, &json!(true), limits),
        LimitKind::EvalDepth,
        5,
    );
}

#[test]
fn eval_steps_cover_loops_and_sort_comparisons() {
    let limits = Limits::default().with_max_eval_steps(20);
    assert_limit(
        search_with_limits("items[?missing]", &json!({"items": vec![0; 30]}), limits),
        LimitKind::EvalSteps,
        20,
    );
    let data = Value::Array((0..40).rev().map(|n| json!(n)).collect());
    assert_limit(
        search_with_limits("sort(@)", &data, limits),
        LimitKind::EvalSteps,
        20,
    );
    assert_limit(
        search_with_limits("length(@)", &json!("abcdefghijklmnopqrstuvwxyz"), limits),
        LimitKind::EvalSteps,
        20,
    );
    assert_eq!(
        search_with_limits("@", &Value::Null, limits).unwrap(),
        Value::Null
    );
}

#[test]
fn output_values_count_nested_copies() {
    let data = json!({"a": [[1],[2]]});
    let limits = Limits::default().with_max_output_values(10);
    for expression in [
        "let $x = a in [$x, $x]",
        "let $x = a in {a:$x,b:$x}",
        "let $x = a in map(&$x, `[0,1]`)",
    ] {
        assert_limit(
            search_with_limits(expression, &data, limits),
            LimitKind::OutputValues,
            10,
        );
    }
    assert_eq!(
        search_with_limits("a", &data, limits.with_max_output_values(5)).unwrap(),
        data["a"]
    );
}

#[test]
fn output_bytes_count_json_escaping_and_keys() {
    let limits = Limits::default().with_max_output_bytes(8);
    assert_eq!(
        search_with_limits("@", &json!("ééé"), limits).unwrap(),
        json!("ééé")
    );
    assert_limit(
        search_with_limits("@", &json!("\n\n\n\n"), limits),
        LimitKind::OutputBytes,
        8,
    );
    assert_limit(
        search_with_limits("@", &json!({"12345678": 0}), limits),
        LimitKind::OutputBytes,
        8,
    );
    assert_limit(
        Expression::compile_with_limits("'123456789'", limits),
        LimitKind::OutputBytes,
        8,
    );
    assert_limit(
        Expression::compile_with_limits("`{\"k\":\"123456789\"}`", limits),
        LimitKind::OutputBytes,
        8,
    );
}

#[test]
fn cache_capacity_clears_and_zero_disables_caching() {
    let runtime = Runtime::with_limits(Limits::default().with_max_cache_entries(2));
    let first = runtime.compile("a").unwrap();
    assert!(Arc::ptr_eq(&first, &runtime.compile("a").unwrap()));
    runtime.compile("b").unwrap();
    assert_eq!(runtime.cache_len(), 2);
    assert!(runtime.compile("(").is_err());
    assert_eq!(runtime.cache_len(), 2);
    runtime.compile("c").unwrap();
    assert_eq!(runtime.cache_len(), 1);
    assert!(!Arc::ptr_eq(&first, &runtime.compile("a").unwrap()));
    runtime.clear_cache();
    assert_eq!(runtime.cache_len(), 0);

    let runtime = Runtime::with_limits(Limits::default().with_max_cache_entries(0));
    let first = runtime.compile("a").unwrap();
    assert!(!Arc::ptr_eq(&first, &runtime.compile("a").unwrap()));
    assert_eq!(runtime.cache_len(), 0);
}

#[test]
fn cache_weight_is_aggregate_and_oversized_entries_preserve_the_cache() {
    let limits = Limits::default().with_max_cache_bytes(1_600);
    let runtime = Runtime::with_limits(limits);
    let first = runtime.compile("a").unwrap();
    let second = runtime.compile("b").unwrap();
    assert_eq!(runtime.cache_len(), 2);

    let oversized = format!("'{}'", "x".repeat(1_024));
    let compiled = runtime.compile(&oversized).unwrap();
    assert_eq!(compiled.as_str(), oversized);
    assert!(!Arc::ptr_eq(&compiled, &runtime.compile(&oversized).unwrap()));
    assert_eq!(runtime.cache_len(), 2);
    assert!(Arc::ptr_eq(&first, &runtime.compile("a").unwrap()));
    assert!(Arc::ptr_eq(&second, &runtime.compile("b").unwrap()));

    runtime.compile("c").unwrap();
    assert_eq!(runtime.cache_len(), 1);
    assert!(!Arc::ptr_eq(&first, &runtime.compile("a").unwrap()));
    runtime.clear_cache();
    runtime.compile("a").unwrap();
    runtime.compile("b").unwrap();
    assert_eq!(runtime.cache_len(), 2);

    let uncached = Runtime::with_limits(limits.with_max_cache_bytes(0));
    assert!(!Arc::ptr_eq(
        &uncached.compile("a").unwrap(),
        &uncached.compile("a").unwrap()
    ));
    assert_eq!(uncached.cache_len(), 0);
}

#[test]
fn concurrent_cache_access_shares_compiled_expressions() {
    let runtime = Runtime::new();
    thread::scope(|scope| {
        let compile = || runtime.compile("a").unwrap();
        let workers: Vec<_> = (0..8).map(|_| scope.spawn(compile)).collect();
        let first = compile();
        for worker in workers {
            assert!(Arc::ptr_eq(&first, &worker.join().unwrap()));
        }
    });
    assert_eq!(runtime.cache_len(), 1);
}

#[test]
fn let_cannot_amplify_join_exponentially() {
    let mut expression = "let $x = '1234567890' in ".to_owned();
    for _ in 0..15 {
        expression.push_str("let $x = join('', [$x,$x]) in ");
    }
    expression.push_str("$x");
    let limits = Limits::default().with_max_output_bytes(2_048);
    assert_limit(
        search_with_limits(&expression, &json!({}), limits),
        LimitKind::OutputBytes,
        2_048,
    );
}

#[test]
fn let_cannot_amplify_array_or_object_exponentially() {
    let limits = Limits::default().with_max_output_values(512);
    for next in ["[$x,$x]", "{l:$x,r:$x}", "[$x,$x][]", "merge({l:$x}, {r:$x})"] {
        let mut expression = "let $x = `[1]` in ".to_owned();
        for _ in 0..12 {
            expression.push_str(&format!("let $x = {next} in "));
        }
        expression.push_str("$x");
        assert_limit(
            search_with_limits(&expression, &json!({}), limits),
            LimitKind::OutputValues,
            512,
        );
    }
}

#[test]
fn cartesian_projection_is_limited_before_materialization() {
    let data = json!({"left": vec![0; 80], "right": vec![1; 80]});
    let limits = Limits::default().with_max_output_values(1_000);
    let expression = "let $right = right in left[*].{copies: $right[*]}";
    assert_limit(
        search_with_limits(expression, &data, limits),
        LimitKind::OutputValues,
        1_000,
    );
}

#[test]
fn serialization_and_reversal_respect_output_bytes() {
    let data = json!({"text": "\\".repeat(12), "parts": ["1234567", "890"], "array": ["12345"]});
    let limits = Limits::default().with_max_output_bytes(15);
    for expression in ["to_string(array)", "reverse(text)", "join('.......', parts)"] {
        let limits = if expression == "to_string(array)" {
            limits.with_max_output_bytes(10)
        } else {
            limits
        };
        assert_limit(
            search_with_limits(expression, &data, limits),
            LimitKind::OutputBytes,
            limits.max_output_bytes(),
        );
    }
}

#[test]
fn slices_and_abs_handle_i64_bounds() {
    let data = json!([0, 1, 2]);
    assert_eq!(
        search(
            "[-9223372036854775808:9223372036854775807:9223372036854775807]",
            &data
        )
        .unwrap(),
        json!([0])
    );
    assert_eq!(search("[::-9223372036854775808]", &data).unwrap(), json!([2]));
    assert_eq!(search("[-9223372036854775808]", &data).unwrap(), Value::Null);
    assert_eq!(
        search("abs(`-9223372036854775808`)", &data).unwrap(),
        json!(9_223_372_036_854_775_808_u64)
    );
    assert_eq!(
        slice_array(data.as_array().unwrap(), None, None, i64::MIN).unwrap(),
        vec![json!(2)]
    );
    assert_eq!(slice_str("é☃", None, None, i64::MIN).unwrap(), "☃");
}

#[test]
fn deep_input_equality_and_materialization_are_bounded() {
    let mut nested = Value::Null;
    for _ in 0..400 {
        nested = Value::Array(vec![nested]);
    }
    assert_limit(is_equal(&nested, &nested), LimitKind::EvalDepth, 64);
    assert_limit(search("@", &nested), LimitKind::EvalDepth, 64);
    assert_limit(
        is_equal_bounded(
            &json!([1, 2, 3]),
            &json!([1, 2, 3]),
            Limits::default().with_max_eval_steps(2),
        ),
        LimitKind::EvalSteps,
        2,
    );
}

#[test]
fn numeric_order_and_overflow_are_checked() {
    let data = json!([u64::MAX, 9_007_199_254_740_993_u64, 9_007_199_254_740_992.0]);
    assert_eq!(search("min(@)", &data).unwrap(), json!(9_007_199_254_740_992.0));
    assert!(!is_equal(&json!(9_007_199_254_740_993_u64), &json!(9_007_199_254_740_992.0)).unwrap());
    assert!(matches!(
        search("sum(`[1e308,1e308]`)", &Value::Null),
        Err(JmesPathError::InvalidValue { .. })
    ));
    assert!(matches!(
        search("`1e10000`", &Value::Null),
        Err(JmesPathError::InvalidValue { .. })
    ));
    assert_eq!(search("to_number('1e10000')", &Value::Null).unwrap(), Value::Null);
}

#[test]
fn captured_scope_chains_have_a_depth_limit_across_pipeline_stages() {
    // Each stage holds onto its input through an expression reference. Its
    // ordinary JSON shape stays shallow even when it retains many prior scopes.
    let mut expression = "let $wrap = &{wrapped: let $held = @ in &$held} in ".to_owned();
    expression.push_str(
        &std::iter::repeat_n("map($wrap, @)", 18)
            .collect::<Vec<_>>()
            .join(" | "),
    );
    expression.push_str(" | length(@)");
    let limits = Limits::default().with_max_eval_depth(32);
    assert_limit(
        search_with_limits(&expression, &json!([{}]), limits),
        LimitKind::EvalDepth,
        32,
    );
}

#[test]
fn serialization_can_fill_its_exact_byte_budget() {
    let limits = Limits::default().with_max_output_bytes(5);
    assert_eq!(
        search_with_limits("to_string(@)", &json!([1]), limits).unwrap(),
        json!("[1]")
    );
}

#[test]
fn expression_references_are_never_equal() {
    assert_eq!(
        search("let $x = &@ in $x == $x", &Value::Null).unwrap(),
        json!(false)
    );
}

#[test]
fn to_number_validates_numeric_grammar_before_parsing() {
    let data = json!(format!(r#""{}""#, r"\u0061".repeat(8_192)));
    assert_eq!(
        search_with_limits("to_number(@)", &data, Limits::default().with_max_output_bytes(4)).unwrap(),
        Value::Null
    );
    for text in [
        "", "+1", "01", "-01", " 1", "1 ", "1.", ".1", "1e", "1e+", "1e1x", "１２",
    ] {
        assert_eq!(
            search("to_number(@)", &json!(text)).unwrap(),
            Value::Null,
            "{text}"
        );
    }
    for (text, expected) in [
        ("-1.25E+2", json!(-125.0)),
        ("0e-1", json!(0.0)),
        ("18446744073709551615", json!(u64::MAX)),
        ("-9223372036854775808", json!(i64::MIN)),
    ] {
        assert_eq!(search("to_number(@)", &json!(text)).unwrap(), expected, "{text}");
    }
}

#[test]
fn arbitrary_precision_input_numbers_are_validated_and_counted() {
    // serde_json rejects this input while parsing unless arbitrary_precision is enabled.
    let Ok(invalid) = serde_json::from_str::<Value>("1e999") else {
        return;
    };
    let expected = JmesPathError::InvalidValue {
        message: "number out of finite range".into(),
    };
    assert_eq!(is_equal(&invalid, &invalid).unwrap_err(), expected);
    let data = json!({"bad": invalid, "items": [0]});
    for query in [
        "bad",
        "bad == bad",
        "bad < `0`",
        "bad <= `0`",
        "bad > `0`",
        "bad >= `0`",
        "abs(bad)",
        "ceil(bad)",
        "floor(bad)",
        "to_number(bad)",
        "let $key = bad in sort_by(items, &$key)",
        "let $key = bad in max_by(items, &$key)",
        "let $key = bad in min_by(items, &$key)",
    ] {
        assert_eq!(search(query, &data).unwrap_err(), expected, "{query}");
    }
    let numbers = Value::Array(vec![data["bad"].clone(), json!(0)]);
    for query in ["sort(@)", "max(@)", "min(@)", "sum(@)", "avg(@)"] {
        assert_eq!(search(query, &numbers).unwrap_err(), expected, "{query}");
    }

    let text = format!("1.{}1", "0".repeat(8_192));
    let finite: Value = serde_json::from_str(&text).unwrap();
    assert_limit(
        search_with_limits("@", &finite, Limits::default().with_max_output_bytes(10)),
        LimitKind::OutputBytes,
        10,
    );
    assert_eq!(search("@", &finite).unwrap(), finite);

    // Underflowed nonzero decimals (1e-400, -1e-400) must be rejected, not silently coerced to 0.0.
    for underflow_text in ["1e-400", "-1e-400"] {
        let underflow: Value = serde_json::from_str(underflow_text).unwrap();
        assert_eq!(
            is_equal(&underflow, &json!(0)).unwrap_err(),
            expected,
            "{underflow_text}"
        );
        assert_eq!(
            search("@ == `0`", &underflow).unwrap_err(),
            expected,
            "{underflow_text}"
        );
        assert_eq!(
            search(&format!("`{underflow_text}`"), &Value::Null).unwrap_err(),
            expected,
            "literal {underflow_text}"
        );
    }
}

#[test]
fn to_number_rejects_underflow_and_accepts_zero_and_subnormal() {
    for text in ["1e-400", "-1e-400", "0.0001e-400"] {
        assert_eq!(
            search("to_number(@)", &json!(text)).unwrap(),
            Value::Null,
            "{text}"
        );
    }
    for (text, expected) in [
        ("0", json!(0)),
        ("-0", json!(0.0)),
        ("0.0", json!(0.0)),
        ("0e-400", json!(0.0)),
        ("-0.0e-400", json!(0.0)),
        ("5e-324", json!(5e-324_f64)),
        ("-5e-324", json!(-5e-324_f64)),
    ] {
        assert_eq!(search("to_number(@)", &json!(text)).unwrap(), expected, "{text}");
    }
}

#[test]
fn quoted_field_lookup_uses_expression_budget_not_output_bytes() {
    let limits = Limits::default().with_max_output_bytes(4);
    assert_eq!(
        search_with_limits("missing", &Value::Null, limits).unwrap(),
        Value::Null
    );
    assert_eq!(
        search_with_limits("\"missing\"", &Value::Null, limits).unwrap(),
        Value::Null
    );
    assert_eq!(
        search_with_limits("\"long.field.name\"", &json!({"long.field.name": 1}), limits).unwrap(),
        json!(1)
    );
}
