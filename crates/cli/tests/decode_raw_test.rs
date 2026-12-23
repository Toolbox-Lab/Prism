//! End-to-end tests for `grat decode` raw XDR handling and `grat batch` (#566).
//!
//! Every test points `--rpc-url` at a closed local port, so any unintended
//! network call fails immediately. Raw XDR inputs are decoded completely
//! offline.

use assert_cmd::Command;
use grat_core::xdr::codec::XdrCodec;
use predicates::prelude::*;
use stellar_xdr::curr::{
    Hash, HostFunction, InvokeContractArgs, InvokeHostFunctionOp, InvokeHostFunctionResult, Memo,
    MuxedAccount, Operation, OperationBody, OperationResult, OperationResultTr, Preconditions,
    ScAddress, ScSymbol, ScVal, SequenceNumber, Transaction, TransactionEnvelope, TransactionExt,
    TransactionResult, TransactionResultExt, TransactionResultResult, TransactionV1Envelope,
    Uint256,
};

/// Nothing listens here, so any network call made by the command fails.
const CLOSED_RPC_URL: &str = "http://127.0.0.1:9";

fn trapped_result_xdr() -> String {
    TransactionResult {
        fee_charged: 450,
        result: TransactionResultResult::TxFailed(
            vec![OperationResult::OpInner(
                OperationResultTr::InvokeHostFunction(InvokeHostFunctionResult::Trapped),
            )]
            .try_into()
            .unwrap(),
        ),
        ext: TransactionResultExt::V0,
    }
    .to_xdr_base64()
    .unwrap()
}

fn success_result_xdr() -> String {
    TransactionResult {
        fee_charged: 250,
        result: TransactionResultResult::TxSuccess(
            vec![OperationResult::OpInner(
                OperationResultTr::InvokeHostFunction(InvokeHostFunctionResult::Success(Hash(
                    [0; 32],
                ))),
            )]
            .try_into()
            .unwrap(),
        ),
        ext: TransactionResultExt::V0,
    }
    .to_xdr_base64()
    .unwrap()
}

fn invoke_envelope_xdr() -> String {
    let operation = Operation {
        source_account: None,
        body: OperationBody::InvokeHostFunction(InvokeHostFunctionOp {
            host_function: HostFunction::InvokeContract(InvokeContractArgs {
                contract_address: ScAddress::Contract(Hash([2; 32])),
                function_name: ScSymbol("transfer".try_into().unwrap()),
                args: vec![ScVal::U32(7)].try_into().unwrap(),
            }),
            auth: vec![].try_into().unwrap(),
        }),
    };
    TransactionEnvelope::Tx(TransactionV1Envelope {
        tx: Transaction {
            source_account: MuxedAccount::Ed25519(Uint256([1; 32])),
            fee: 500,
            seq_num: SequenceNumber(42),
            cond: Preconditions::None,
            memo: Memo::None,
            operations: vec![operation].try_into().unwrap(),
            ext: TransactionExt::V0,
        },
        signatures: vec![].try_into().unwrap(),
    })
    .to_xdr_base64()
    .unwrap()
}

/// A `grat` command isolated from the user's home folder, cache and network.
fn grat(home: &tempfile::TempDir) -> Command {
    let mut cmd = Command::cargo_bin("grat").expect("the grat binary should build");
    cmd.env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .env("XDG_CACHE_HOME", home.path().join(".cache"))
        .args(["--offline", "--no-color", "--rpc-url", CLOSED_RPC_URL]);
    cmd
}

#[test]
fn raw_result_decodes_offline_to_structured_json() {
    let home = tempfile::tempdir().unwrap();

    let assert = grat(&home)
        .args(["--output", "json", "decode", "--raw", &trapped_result_xdr()])
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be JSON");
    assert_eq!(report["error_name"], "Trapped");
    assert_eq!(report["error_category"], "Soroban");
    assert_eq!(report["severity"], "error");
    assert!(!report["root_causes"].as_array().unwrap().is_empty());
    assert!(!report["suggested_fixes"].as_array().unwrap().is_empty());
    assert_eq!(
        report["transaction_context"]["fee"]["total_charged_fee"],
        450
    );
}

#[test]
fn decode_auto_detects_raw_xdr_without_the_raw_flag() {
    let home = tempfile::tempdir().unwrap();

    let assert = grat(&home)
        .args(["--output", "json", "decode", &trapped_result_xdr()])
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be JSON");
    assert_eq!(report["error_name"], "Trapped");
    assert_eq!(
        report["transaction_context"]["tx_hash"],
        grat_core::decode::raw_xdr::RAW_XDR_LABEL
    );
}

#[test]
fn raw_result_renders_causes_fixes_and_fees_for_humans() {
    let home = tempfile::tempdir().unwrap();

    grat(&home)
        .args(["decode", "--raw", &trapped_result_xdr()])
        .assert()
        .success()
        .stdout(predicate::str::contains("Trapped"))
        .stdout(predicate::str::contains("COMMON CAUSES"))
        .stdout(predicate::str::contains("SUGGESTED FIXES"))
        .stdout(predicate::str::contains("FEE BREAKDOWN"))
        .stdout(predicate::str::contains(
            "No resource usage data is available for this transaction.",
        ));
}

#[test]
fn short_flag_prints_one_line() {
    let home = tempfile::tempdir().unwrap();

    let assert = grat(&home)
        .args(["decode", "--raw", "--short", &trapped_result_xdr()])
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert_eq!(stdout.trim().lines().count(), 1, "{stdout}");
    assert!(stdout.starts_with("[Soroban] Trapped:"), "{stdout}");
}

#[test]
fn envelope_and_result_name_the_failing_contract_function() {
    let home = tempfile::tempdir().unwrap();
    let input = format!("{},{}", invoke_envelope_xdr(), trapped_result_xdr());

    let assert = grat(&home)
        .args(["--output", "json", "decode", "--raw", &input])
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("stdout should be JSON");
    assert_eq!(report["error_name"], "Trapped");
    assert_eq!(report["transaction_context"]["function_name"], "transfer");
    assert_eq!(report["transaction_context"]["fee"]["bid_fee"], 500);
}

#[test]
fn save_writes_the_json_report_and_creates_folders() {
    let home = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("reports").join("decode.json");

    grat(&home)
        .args(["decode", "--raw", &trapped_result_xdr(), "--save"])
        .arg(&path)
        .assert()
        .success()
        .stderr(predicate::str::contains("Saved report to"));

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved[0]["error_name"], "Trapped");
}

#[test]
fn raw_decode_does_not_touch_command_history() {
    let home = tempfile::tempdir().unwrap();

    grat(&home)
        .args(["decode", "--raw", &trapped_result_xdr()])
        .assert()
        .success();

    assert!(!home.path().join(".grat").join("history.json").exists());
}

#[test]
fn invalid_raw_input_fails_with_a_clear_message() {
    let home = tempfile::tempdir().unwrap();

    grat(&home)
        .args(["decode", "--raw", "AAAA"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Could not decode raw XDR"))
        .stderr(predicate::str::contains("not a TransactionEnvelope"));
}

#[test]
fn batch_decodes_raw_xdr_from_an_input_file_and_prints_summary() {
    let home = tempfile::tempdir().unwrap();
    let input_file = home.path().join("batch-inputs.txt");
    let contents = format!(
        "# one failure and one success\n{}\n\n{}\n",
        trapped_result_xdr(),
        success_result_xdr()
    );
    std::fs::write(&input_file, contents).unwrap();

    let assert = grat(&home)
        .args(["batch"])
        .arg(&input_file)
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert!(stdout.contains("Batch Decoding Summary"), "{stdout}");
    assert!(stdout.contains("Trapped"), "{stdout}");
    assert!(stdout.contains("TxSuccess"), "{stdout}");
    assert!(stdout.contains("Soroban"), "{stdout}");
    assert!(stdout.contains("Transaction"), "{stdout}");
}

#[test]
fn batch_aggregates_failures_alongside_successful_decodes() {
    let home = tempfile::tempdir().unwrap();
    let input_file = home.path().join("batch-with-bad-entry.txt");
    // 16 base64 characters decode to bytes that are not any supported XDR type.
    let contents = format!("{}\nAAAAAAAAAAAAAAAA\n", trapped_result_xdr());
    std::fs::write(&input_file, contents).unwrap();

    let assert = grat(&home)
        .args(["batch", "--file"])
        .arg(&input_file)
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Failed to decode transaction AAAAAAAAAAAAAAAA",
        ))
        .stderr(predicate::str::contains("Could not decode raw XDR"));

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert!(stdout.contains("Batch Decoding Summary"), "{stdout}");
    assert!(stdout.contains("Trapped"), "{stdout}");
}

#[test]
fn batch_json_output_aggregates_successes_and_failures() {
    let home = tempfile::tempdir().unwrap();
    let input_file = home.path().join("batch-json.txt");
    let contents = format!(
        "{}\n{}\nAAAAAAAAAAAAAAAA\n",
        trapped_result_xdr(),
        success_result_xdr()
    );
    std::fs::write(&input_file, contents).unwrap();

    let assert = grat(&home)
        .args(["--output", "json", "batch", "--file"])
        .arg(&input_file)
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Failed to decode transaction AAAAAAAAAAAAAAAA",
        ));

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    let payload: serde_json::Value =
        serde_json::from_str(&stdout).expect("batch stdout should be JSON");
    assert_eq!(payload["total"], 3);
    assert_eq!(payload["succeeded"], 2);
    assert_eq!(payload["failed"], 1);
    assert_eq!(payload["results"][0]["reports"][0]["error_name"], "Trapped");
    assert_eq!(
        payload["results"][1]["reports"][0]["error_name"],
        "TxSuccess"
    );
    assert_eq!(payload["errors"][0]["input"], "AAAAAAAAAAAAAAAA");
    assert!(payload["errors"][0]["error"]
        .as_str()
        .unwrap()
        .contains("Could not decode raw XDR"));
}

#[test]
fn batch_short_output_prints_one_line_per_report() {
    let home = tempfile::tempdir().unwrap();
    let input_file = home.path().join("batch-short.txt");
    let contents = format!("{}\n{}\n", trapped_result_xdr(), success_result_xdr());
    std::fs::write(&input_file, contents).unwrap();

    let assert = grat(&home)
        .args(["--output", "short", "batch"])
        .arg(&input_file)
        .assert()
        .success();

    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{stdout}");
    assert!(
        lines[0].starts_with("raw-xdr: [Soroban] Trapped:"),
        "{stdout}"
    );
    assert!(
        lines[1].starts_with("raw-xdr: [Transaction] TxSuccess:"),
        "{stdout}"
    );
}

#[test]
fn batch_save_writes_aggregated_json_for_any_output_format() {
    let home = tempfile::tempdir().unwrap();
    let input_file = home.path().join("batch-save.txt");
    std::fs::write(&input_file, format!("{}\n", trapped_result_xdr())).unwrap();
    let out_dir = tempfile::tempdir().unwrap();
    let path = out_dir.path().join("reports").join("batch.json");

    grat(&home)
        .args(["--output", "short", "--save"])
        .arg(&path)
        .arg("batch")
        .arg(&input_file)
        .assert()
        .success()
        .stderr(predicate::str::contains("Saved report to"));

    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["total"], 1);
    assert_eq!(saved["succeeded"], 1);
    assert_eq!(saved["failed"], 0);
    assert_eq!(saved["results"][0]["reports"][0]["error_name"], "Trapped");
}

#[test]
fn decode_hash_offline_uses_only_the_local_cache() {
    let home = tempfile::tempdir().unwrap();
    let hash = "ab".repeat(32);

    grat(&home)
        .args(["decode", &hash])
        .assert()
        .failure()
        .stderr(predicate::str::contains("while offline"))
        .stderr(predicate::str::contains("not in the local cache"))
        .stderr(predicate::str::contains("Failed to fetch transaction").not());
}
