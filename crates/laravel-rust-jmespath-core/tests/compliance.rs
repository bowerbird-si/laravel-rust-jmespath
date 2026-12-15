//! JMESPath specification and JEP-18 compliance fixtures.

use laravel_rust_jmespath_core::{Runtime, is_equal};
use serde_json::Value;

fn run(files: &[(&str, &str)], count: usize) {
    let runtime = Runtime::new();
    let mut failures = Vec::new();
    let mut cases = 0;
    for (file, text) in files {
        let groups: Value = serde_json::from_str(text).unwrap_or_else(|error| panic!("{file}: {error}"));
        for group in groups
            .as_array()
            .unwrap_or_else(|| panic!("{file}: expected group array"))
        {
            for case in group["cases"]
                .as_array()
                .unwrap_or_else(|| panic!("{file}: expected cases"))
            {
                cases += 1;
                let expression = case["expression"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{file}: missing expression in {case}"));
                let actual = runtime.search(expression, &group["given"]);
                let passed = match (&actual, case.get("error")) {
                    (Ok(value), None) => case
                        .get("result")
                        .is_some_and(|expected| is_equal(value, expected) == Ok(true)),
                    (Err(error), Some(expected)) => expected.as_str() == Some(error.compliance_kind()),
                    _ => false,
                };
                if !passed {
                    failures.push(format!("{file}: {expression:?} {case} produced {actual:?}"));
                }
            }
        }
    }
    assert_eq!(cases, count, "compliance fixture count");
    assert!(
        failures.is_empty(),
        "{} of {cases} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

macro_rules! official {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("compliance/jmespath-test/", $name, ".json")))),+]
    };
}

#[test]
fn jmespath_test() {
    run(
        official![
            "basic",
            "boolean",
            "current",
            "escape",
            "filters",
            "functions",
            "identifiers",
            "indices",
            "literal",
            "multiselect",
            "pipe",
            "slice",
            "syntax",
            "unicode",
            "wildcard",
        ],
        892,
    );
}

#[test]
fn php_letexpr() {
    run(
        &[("letexpr", include_str!("compliance/jmespath-php/letexpr.json"))],
        117,
    );
}
