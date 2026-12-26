use grat_cli::commands::inspect::{
    build_inspect_report, render_inspect_report, InspectOutput, InspectReport, OperationInfo,
};
use grat_core::decode::function_call_decoder::DecodedArgument;
use grat_core::network::config::NetworkConfig;
use grat_core::rpc::client::{GetTransactionResponse, TransactionStatus};
use grat_core::types::report::{FeeBreakdown, ResourceSummary};
use grat_core::xdr::codec::XdrCodec;
use serde_json::json;
use stellar_xdr::curr::{
    ExtensionPoint, Hash, HostFunction, InvokeContractArgs, InvokeHostFunctionOp, Memo,
    MuxedAccount, Operation, OperationBody, Preconditions, ScAddress, ScSymbol, ScVal,
    SequenceNumber, SorobanAuthorizationEntry, SorobanAuthorizedFunction,
    SorobanAuthorizedInvocation, SorobanCredentials, SorobanTransactionMeta,
    SorobanTransactionMetaExt, Transaction, TransactionEnvelope, TransactionExt, TransactionMeta,
    TransactionMetaV3, TransactionV1Envelope, Uint256,
};

fn sample_report() -> InspectReport {
    InspectReport {
        tx_hash: "abc123".to_string(),
        status: "SUCCESS".to_string(),
        network: "testnet".to_string(),
        ledger_sequence: Some(42),
        latest_ledger: 100,
        created_at: Some("2024-01-01T00:00:00Z".to_string()),
        application_order: Some(1),
        source_account: Some("GSOURCE".to_string()),
        fee: FeeBreakdown {
            total_charged_fee: 100,
            inclusion_fee: 50,
            resource_fee: 50,
            refundable_resource_fee: 25,
            refundable_fee: 25,
            non_refundable_fee: 25,
            bid_fee: Some(120),
        },
        resources: ResourceSummary {
            cpu_instructions_used: 10,
            cpu_instructions_limit: 100,
            memory_bytes_used: 20,
            memory_bytes_limit: 200,
            read_bytes: 3,
            read_bytes_limit: 30,
            write_bytes: 4,
        },
        operations: vec![OperationInfo {
            index: 0,
            operation_type: "InvokeHostFunction".to_string(),
            source_account: None,
            contract_id: Some("CABC".to_string()),
            function_name: Some("transfer".to_string()),
            arguments: vec![DecodedArgument {
                name: "amount".to_string(),
                value: json!(10),
                formatted: "10".to_string(),
            }],
            return_value: Some("true".to_string()),
        }],
        return_value: Some("true".to_string()),
        auth_entries: Vec::new(),
    }
}

#[test]
fn inspect_human_output_includes_metadata_operations_and_arguments() {
    let rendered = render_inspect_report(&sample_report(), InspectOutput::Human);

    assert!(rendered.contains("Transaction: abc123"));
    assert!(rendered.contains("Status:      SUCCESS"));
    assert!(rendered.contains("Network:     testnet"));
    assert!(rendered.contains("CABC.transfer"));
    assert!(rendered.contains("amount: 10"));
    assert!(rendered.contains("return: true"));
    assert!(rendered.contains("Authorization Entries (0)"));
}

#[test]
fn inspect_json_output_is_machine_readable() {
    let rendered = render_inspect_report(&sample_report(), InspectOutput::Json);
    let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();

    assert_eq!(parsed["tx_hash"], "abc123");
    assert_eq!(parsed["status"], "SUCCESS");
    assert_eq!(parsed["operations"][0]["contract_id"], "CABC");
    assert_eq!(parsed["operations"][0]["function_name"], "transfer");
    assert_eq!(parsed["operations"][0]["arguments"][0]["name"], "amount");
    assert_eq!(parsed["operations"][0]["arguments"][0]["formatted"], "10");
    assert_eq!(parsed["return_value"], "true");
}

#[test]
fn build_inspect_report_decodes_operations_arguments_return_value_and_auth() {
    let contract = ScAddress::Contract(Hash([7; 32]));
    let host_function = HostFunction::InvokeContract(InvokeContractArgs {
        contract_address: contract.clone(),
        function_name: ScSymbol("transfer".try_into().unwrap()),
        args: vec![
            ScVal::U32(10),
            ScVal::Address(ScAddress::Contract(Hash([3; 32]))),
        ]
        .try_into()
        .unwrap(),
    });
    let auth_entry = SorobanAuthorizationEntry {
        credentials: SorobanCredentials::SourceAccount,
        root_invocation: SorobanAuthorizedInvocation {
            function: SorobanAuthorizedFunction::ContractFn(InvokeContractArgs {
                contract_address: contract,
                function_name: ScSymbol("transfer".try_into().unwrap()),
                args: Vec::new().try_into().unwrap(),
            }),
            sub_invocations: Vec::new().try_into().unwrap(),
        },
    };
    let operation = Operation {
        source_account: None,
        body: OperationBody::InvokeHostFunction(InvokeHostFunctionOp {
            host_function,
            auth: vec![auth_entry].try_into().unwrap(),
        }),
    };
    let tx = Transaction {
        source_account: MuxedAccount::Ed25519(Uint256([1u8; 32])),
        fee: 100,
        seq_num: SequenceNumber(1),
        cond: Preconditions::None,
        memo: Memo::None,
        operations: vec![operation].try_into().unwrap(),
        ext: TransactionExt::V0,
    };
    let envelope = TransactionEnvelope::Tx(TransactionV1Envelope {
        tx,
        signatures: Vec::new().try_into().unwrap(),
    });
    let meta = TransactionMeta::V3(TransactionMetaV3 {
        ext: ExtensionPoint::V0,
        tx_changes_before: Vec::new().try_into().unwrap(),
        operations: Vec::new().try_into().unwrap(),
        tx_changes_after: Vec::new().try_into().unwrap(),
        soroban_meta: Some(SorobanTransactionMeta {
            ext: SorobanTransactionMetaExt::V0,
            events: Vec::new().try_into().unwrap(),
            return_value: ScVal::U32(42),
            diagnostic_events: Vec::new().try_into().unwrap(),
        }),
    });

    let response = GetTransactionResponse {
        status: TransactionStatus::Success,
        latest_ledger: 100,
        latest_ledger_close_time: None,
        oldest_ledger: None,
        oldest_ledger_close_time: None,
        ledger: Some(99),
        created_at: Some("2024-01-01T00:00:00Z".to_string()),
        application_order: Some(1),
        fee_bump: None,
        envelope_xdr: Some(envelope.to_xdr_base64().unwrap()),
        result_xdr: None,
        result_meta_xdr: Some(meta.to_xdr_base64().unwrap()),
    };

    let report = build_inspect_report("hash", &NetworkConfig::testnet(), &response).unwrap();

    assert_eq!(report.status, "SUCCESS");
    assert_eq!(report.ledger_sequence, Some(99));
    assert_eq!(report.return_value.as_deref(), Some("42"));
    assert_eq!(report.operations.len(), 1);

    let operation = &report.operations[0];
    assert_eq!(operation.function_name.as_deref(), Some("transfer"));
    assert!(operation.contract_id.as_deref().unwrap().starts_with('C'));
    assert_eq!(operation.arguments.len(), 2);
    assert_eq!(operation.arguments[0].formatted, "10");
    assert_eq!(operation.return_value.as_deref(), Some("42"));
    assert_eq!(report.auth_entries.len(), 1);

    let rendered = render_inspect_report(&report, InspectOutput::Human);
    assert!(rendered.contains("C"));
    assert!(rendered.contains("transfer"));
    assert!(rendered.contains("source account"));
    assert!(rendered.contains("-> C"));
}

#[test]
fn build_inspect_report_rejects_not_found_transactions() {
    let response = GetTransactionResponse {
        status: TransactionStatus::NotFound,
        latest_ledger: 100,
        latest_ledger_close_time: None,
        oldest_ledger: None,
        oldest_ledger_close_time: None,
        ledger: None,
        created_at: None,
        application_order: None,
        fee_bump: None,
        envelope_xdr: None,
        result_xdr: None,
        result_meta_xdr: None,
    };

    let error = build_inspect_report("missing", &NetworkConfig::testnet(), &response).unwrap_err();
    assert!(error.to_string().contains("Transaction not found"));
}
