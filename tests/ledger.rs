//! Cross-check the parity ledger against the integration test sources.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use toml::Value;

fn declared_tests() -> BTreeSet<String> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut names = BTreeSet::new();

    for entry in fs::read_dir(&directory).expect("tests directory") {
        let path = entry.expect("test entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("test source");
        let mut expects_test = false;
        for line in source.lines() {
            let line = line.trim();
            if line == "#[test]" {
                expects_test = true;
                continue;
            }
            if expects_test {
                if let Some(rest) = line.strip_prefix("fn ") {
                    let name = rest
                        .split(['(', '<'])
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        names.insert(name);
                    }
                }
                expects_test = false;
            }
        }
    }

    names
}

#[test]
fn parity_ledger_is_well_formed() {
    let ledger: Value =
        toml::from_str(include_str!("../PARITY_LEDGER.toml")).expect("ledger parses");
    let features = ledger
        .get("feature")
        .and_then(Value::as_array)
        .expect("feature array");
    let declared = declared_tests();
    let mut seen = BTreeSet::new();

    for feature in features {
        let table = feature.as_table().expect("feature table");
        let id = table.get("id").and_then(Value::as_str).expect("feature id");
        assert!(seen.insert(id.to_string()), "duplicate feature id {id}");

        let status = table
            .get("status")
            .and_then(Value::as_str)
            .expect("feature status");
        assert!(
            matches!(status, "done" | "partial" | "todo" | "platform"),
            "{id} has invalid status {status}"
        );

        let weight = table
            .get("weight")
            .and_then(Value::as_integer)
            .expect("feature weight");
        assert!(
            (1..=3).contains(&weight),
            "{id} has invalid weight {weight}"
        );

        let wave = table
            .get("wave")
            .and_then(Value::as_integer)
            .expect("feature wave");
        assert!((0..=4).contains(&wave), "{id} has invalid wave {wave}");

        let tests: Vec<&str> = table
            .get("tests")
            .and_then(Value::as_array)
            .expect("feature tests")
            .iter()
            .map(|value| value.as_str().expect("test name"))
            .collect();

        if status == "done" {
            assert!(!tests.is_empty(), "{id} is done but has no tests");
        }

        for test in tests {
            assert!(
                declared.contains(test),
                "{id} references missing test {test}"
            );
        }
    }

    assert!(!seen.is_empty(), "ledger has no features");
}
