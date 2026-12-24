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
}
