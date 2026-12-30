//! Tests for `grat search-error` (issue #570).

use grat_cli::commands::search_error::{parse_category, search_entries};
use grat_core::taxonomy::{
    loader::TaxonomyDatabase,
    schema::{ErrorCategory, TaxonomyEntry},
};

fn embedded() -> TaxonomyDatabase {
    TaxonomyDatabase::load_embedded().expect("embedded taxonomy must load")
}

fn sample_entry() -> TaxonomyEntry {
    embedded()
        .all_entries()
        .first()
        .cloned()
        .expect("embedded taxonomy must have entries")
}

#[test]
fn finds_an_entry_by_numeric_code() {
    let database = embedded();
    let sample = sample_entry();

    let results = search_entries(&database, &sample.code.to_string(), None, 10);

    assert!(
        results
            .iter()
            .any(|entry| entry.id == sample.id && entry.code == sample.code),
        "code {} should resolve to {}",
        sample.code,
        sample.id
    );
}

#[test]
fn finds_entries_by_keyword() {
    let database = embedded();

    let results = search_entries(&database, "budget", None, 10);

    assert!(
        !results.is_empty(),
        "'budget' should match taxonomy entries"
    );
}

#[test]
fn filters_results_by_category() {
    let database = embedded();

    let results = search_entries(&database, "error", Some(&ErrorCategory::Auth), 50);

    assert!(results
        .iter()
        .all(|entry| entry.category == ErrorCategory::Auth));
}

#[test]
fn honours_the_result_limit() {
    let database = embedded();

    let unlimited = search_entries(&database, "error", None, usize::MAX);
    let limited = search_entries(&database, "error", None, 1);

    assert!(
        unlimited.len() > 1,
        "fixture query should match several entries"
    );
    assert_eq!(limited.len(), 1);
}

#[test]
fn returns_nothing_for_an_unknown_query() {
    let database = embedded();

    let results = search_entries(&database, "zzzz-no-such-error-zzzz", None, 10);

    assert!(results.is_empty());
}

#[test]
fn parses_category_names_case_insensitively() {
    assert_eq!(parse_category("auth"), Some(ErrorCategory::Auth));
    assert_eq!(parse_category("AUTH"), Some(ErrorCategory::Auth));
    assert_eq!(parse_category("Wasm"), Some(ErrorCategory::Wasm));
    assert_eq!(parse_category("nonsense"), None);
use assert_cmd::Command;
use serde_json::Value;

fn grat() -> Command {
    Command::cargo_bin("grat").expect(
        "Failed to find or build 'grat' binary. Ensure the project compiles on this platform.",
    )
}

#[test]
fn test_search_error_json_output_is_a_valid_json_array() {
    let mut cmd = grat();
    cmd.args(["search-error", "budget", "--output", "json", "--offline"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);

    let payload: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("search-error --output json must emit valid JSON ({e}):\n{stdout}")
    });

    let entries = payload
        .as_array()
        .unwrap_or_else(|| panic!("search-error --output json must emit a JSON array:\n{stdout}"));

    assert!(
        !entries.is_empty(),
        "expected at least one taxonomy entry matching 'budget':\n{stdout}"
    );

    for entry in entries {
        let object = entry
            .as_object()
            .unwrap_or_else(|| panic!("expected JSON objects in the results array:\n{stdout}"));

        for field in ["category", "code", "name", "summary", "severity"] {
            assert!(
                object.contains_key(field),
                "result entry is missing the '{field}' field:\n{stdout}"
            );
        }

        assert!(object["category"].is_string());
        assert!(object["code"].is_u64());
        assert!(object["name"].is_string());
        assert!(object["summary"].is_string());
        assert!(object["severity"].is_string());
    }
}

#[test]
fn test_search_error_json_output_is_an_empty_array_when_nothing_matches() {
    let mut cmd = grat();
    cmd.args([
        "search-error",
        "zzz-no-such-taxonomy-entry-zzz",
        "--output",
        "json",
        "--offline",
    ]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);

    let payload: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("search-error --output json must emit valid JSON ({e}):\n{stdout}")
    });

    let entries = payload
        .as_array()
        .unwrap_or_else(|| panic!("search-error --output json must emit a JSON array:\n{stdout}"));

    assert!(
        entries.is_empty(),
        "expected an empty JSON array when no entry matches:\n{stdout}"
    );
}

#[test]
fn test_search_error_finds_entries_by_common_cause() {
    // Regression test for the documented example: "balance" only appears in the
    // `common_causes` remediation text of the embedded taxonomy.
    let mut cmd = grat();
    cmd.args(["search-error", "balance", "--offline"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);

    assert!(
        stdout.contains("ContractError") && stdout.contains("IntegerDivisionByZero"),
        "expected entries whose common causes mention 'balance':\n{stdout}"
    );
}

#[test]
fn test_search_error_human_output_still_renders_a_table() {
    let mut cmd = grat();
    cmd.args(["search-error", "budget", "--offline"]);

    let assert = cmd.assert().success();
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout);

    assert!(
        stdout.contains("Category") && stdout.contains("Code") && stdout.contains("Summary"),
        "human output should still render the table headers:\n{stdout}"
    );
    assert!(
        serde_json::from_str::<Value>(&stdout).is_err(),
        "human output should not be JSON:\n{stdout}"
    );
}
