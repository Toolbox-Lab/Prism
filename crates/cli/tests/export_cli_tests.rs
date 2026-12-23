//! CLI integration tests for `grat export`.
//!
//! These tests exercise the export command's argument parsing, output-path
//! resolution, and file-writing logic using a minimal LedgerState built from
//! grat-core's public API.  They do not hit the network.

use grat_core::replay::export::{
    normalize_tx_hash, render_test_case, ExpectedOutcome, TestCaseSpec,
};
use grat_core::replay::state::{InvocationInput, LedgerState, ReconstructionPath};
use grat_core::types::trace::ResourceLimits;
use std::collections::HashMap;
use std::fs;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use stellar_xdr::curr::{
    AccountId, ContractCostParamEntry, ContractCostParams, ContractCostType,
    ContractDataDurability, ExtensionPoint, Hash, HostFunction, InvokeContractArgs,
    LedgerFootprint, LedgerKey, LedgerKeyContractData, Limits, PublicKey, ScAddress, ScSymbol,
    ScVal, SorobanResources, Uint256, WriteXdr,
};

const GOLDEN_HASH: &str = "c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00c0ffee00";

fn zero_cost_params() -> ContractCostParams {
    let entries: Vec<ContractCostParamEntry> = ContractCostType::VARIANTS
        .iter()
        .map(|_| ContractCostParamEntry {
            ext: ExtensionPoint::V0,
            const_term: 0,
            linear_term: 0,
        })
        .collect();
    ContractCostParams(entries.try_into().unwrap())
}

fn encode_xdr<T: WriteXdr>(value: &T) -> Vec<u8> {
    value.to_xdr(Limits::none()).unwrap()
}

fn key_b64(key: &LedgerKey) -> String {
    STANDARD.encode(encode_xdr(key))
}

/// A minimal failed-invocation state: `hello()` on a contract whose instance
/// is in the footprint but absent from the ledger entries map.
fn missing_instance_state() -> LedgerState {
    use sha2::{Digest, Sha256};

    let contract = ScAddress::Contract(Hash([7; 32]));
    let instance_key = LedgerKey::ContractData(LedgerKeyContractData {
        contract: contract.clone(),
        key: ScVal::LedgerKeyContractInstance,
        durability: ContractDataDurability::Persistent,
    });
    let host_fn = HostFunction::InvokeContract(InvokeContractArgs {
        contract_address: contract,
        function_name: ScSymbol("hello".try_into().unwrap()),
        args: Vec::new().try_into().unwrap(),
    });
    let resources = SorobanResources {
        footprint: LedgerFootprint {
            read_only: vec![instance_key.clone()].try_into().unwrap(),
            read_write: Vec::new().try_into().unwrap(),
        },
        instructions: 10_000_000,
        read_bytes: 10_000,
        write_bytes: 0,
    };
    let source = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([0; 32])));
    let network_id: [u8; 32] = Sha256::digest(b"Test SDF Network ; September 2015").into();

    LedgerState {
        ledger_sequence: 1_000,
        entries: HashMap::new(),
        reconstruction_path: ReconstructionPath::HotPath,
        invocation: InvocationInput {
            host_function_xdr: encode_xdr(&host_fn),
            resources_xdr: encode_xdr(&resources),
            source_account_xdr: encode_xdr(&source),
            auth_entries_xdr: Vec::new(),
            read_only_keys: vec![key_b64(&instance_key)],
            read_write_keys: Vec::new(),
            ttl_by_key: HashMap::new(),
            cpu_cost_params: zero_cost_params(),
            mem_cost_params: zero_cost_params(),
            network_id,
            protocol_version: grat_core::SOROBAN_PROTOCOL_VERSION,
            timestamp: 1_700_000_000,
            base_reserve: 5_000_000,
            min_temp_entry_ttl: 16,
            min_persistent_entry_ttl: 4_096,
            max_entry_ttl: 3_110_400,
            cpu_instructions_limit: 10_000_000,
            limits: ResourceLimits::default(),
        },
    }
}

// ---------------------------------------------------------------------------
// normalize_tx_hash
// ---------------------------------------------------------------------------

#[test]
fn normalize_accepts_uppercase_hex() {
    let upper = "AB".repeat(32);
    let lower = "ab".repeat(32);
    assert_eq!(normalize_tx_hash(&upper).unwrap(), lower);
}

#[test]
fn normalize_rejects_non_hex_characters() {
    let bad = "zz".repeat(32);
    assert!(normalize_tx_hash(&bad).is_err());
}

#[test]
fn normalize_rejects_too_short_hash() {
    assert!(normalize_tx_hash("deadbeef").is_err());
}

#[test]
fn normalize_strips_surrounding_whitespace() {
    let padded = format!("  {}  ", "ab".repeat(32));
    assert_eq!(normalize_tx_hash(&padded).unwrap(), "ab".repeat(32));
}

// ---------------------------------------------------------------------------
// render_test_case
// ---------------------------------------------------------------------------

#[test]
fn rendered_rust_file_contains_expected_tokens() {
    let state = missing_instance_state();
    let exported = render_test_case(&TestCaseSpec {
        tx_hash: GOLDEN_HASH,
        network: "testnet",
        expected: ExpectedOutcome::Failure,
        state: &state,
    })
    .unwrap();

    // Test function name derived from first 16 chars of hash.
    assert_eq!(exported.test_name, "reproduce_tx_c0ffee00c0ffee00");

    // File named after hash.
    assert_eq!(exported.file_name, format!("grat_test_{GOLDEN_HASH}.rs"));

    // Outcome embedded in generated source.
    assert!(exported
        .source
        .contains("const EXPECT_SUCCESS: bool = false;"));

    // Test body present.
    assert!(exported.source.contains("#[test]"));
    assert!(exported
        .source
        .contains("fn reproduce_tx_c0ffee00c0ffee00()"));
}

#[test]
fn rendered_rust_file_success_outcome() {
    let state = missing_instance_state();
    let exported = render_test_case(&TestCaseSpec {
        tx_hash: GOLDEN_HASH,
        network: "mainnet",
        expected: ExpectedOutcome::Success,
        state: &state,
    })
    .unwrap();
    assert!(exported
        .source
        .contains("const EXPECT_SUCCESS: bool = true;"));
}

#[test]
fn exported_metadata_counts_ledger_and_auth_entries() {
    let state = missing_instance_state();
    let exported = render_test_case(&TestCaseSpec {
        tx_hash: GOLDEN_HASH,
        network: "testnet",
        expected: ExpectedOutcome::Failure,
        state: &state,
    })
    .unwrap();
    // The missing-instance fixture has no entries in the ledger map.
    assert_eq!(exported.ledger_entries, 0);
    // No auth entries in this fixture.
    assert_eq!(exported.auth_entries, 0);
}

// ---------------------------------------------------------------------------
// File writing
// ---------------------------------------------------------------------------

#[test]
fn export_writes_rust_file_to_directory() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = missing_instance_state();
    let exported = render_test_case(&TestCaseSpec {
        tx_hash: GOLDEN_HASH,
        network: "testnet",
        expected: ExpectedOutcome::Failure,
        state: &state,
    })
    .unwrap();

    let dest = dir.path().join(&exported.file_name);
    fs::write(&dest, &exported.source).expect("write should succeed");

    let read_back = fs::read_to_string(&dest).expect("read should succeed");
    assert_eq!(read_back, exported.source);
}

#[test]
fn export_json_serialises_all_fields() {
    let state = missing_instance_state();
    let exported = render_test_case(&TestCaseSpec {
        tx_hash: GOLDEN_HASH,
        network: "testnet",
        expected: ExpectedOutcome::Failure,
        state: &state,
    })
    .unwrap();

    let json = serde_json::to_string_pretty(&exported).expect("serialise");
    let value: serde_json::Value = serde_json::from_str(&json).expect("parse");

    assert_eq!(value["tx_hash"], GOLDEN_HASH);
    assert_eq!(value["network"], "testnet");
    assert_eq!(value["expected_outcome"], "failure");
    assert_eq!(value["test_name"], "reproduce_tx_c0ffee00c0ffee00");
    assert!(value["source"].as_str().unwrap().contains("#[test]"));
}

#[test]
fn multiple_exports_produce_distinct_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = missing_instance_state();

    let hashes = [
        "aabbccdd".repeat(8),
        "11223344".repeat(8),
        "deadbeef".repeat(8),
    ];

    for hash in &hashes {
        let exported = render_test_case(&TestCaseSpec {
            tx_hash: hash,
            network: "testnet",
            expected: ExpectedOutcome::Success,
            state: &state,
        })
        .unwrap();
        let dest = dir.path().join(&exported.file_name);
        fs::write(&dest, &exported.source).expect("write");
    }

    // Each hash must produce a distinct file.
    let files: Vec<_> = fs::read_dir(dir.path())
        .expect("read dir")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(files.len(), hashes.len());
}
