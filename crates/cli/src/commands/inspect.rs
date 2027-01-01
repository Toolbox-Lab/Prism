use anyhow::{anyhow, Context, Result};
use clap::ValueEnum;
use grat_core::decode::auth::{scval_to_readable_string, AuthChain, AuthCredential};
use grat_core::decode::fee_analyzer::analyze_fee_breakdown;
use grat_core::decode::function_call_decoder::{DecodedArgument, FunctionCallDecoder};
use grat_core::decode::resource_analyzer::TransactionResultMeta;
use grat_core::network::config::NetworkConfig;
use grat_core::rpc::client::{GetTransactionResponse, SorobanRpcClient, TransactionStatus};
use grat_core::types::report::{FeeBreakdown, ResourceSummary};
use grat_core::xdr::codec::XdrCodec;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use stellar_xdr::curr::{
    FeeBumpTransactionInnerTx, HostFunction, MuxedAccount, Operation, OperationBody, ScVal,
    SorobanTransactionMeta, Transaction, TransactionEnvelope, TransactionExt, TransactionMeta,
    TransactionV1Envelope,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum InspectOutput {
    /// Human-readable transaction summary.
    #[default]
    Human,
    /// Machine-readable JSON report.
    Json,
}

#[derive(Debug, Clone, clap::Args)]
pub struct InspectArgs {
    /// Transaction hash to inspect.
    pub tx_hash: String,

    #[arg(long, value_enum)]
    pub output: Option<InspectOutput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationInfo {
    pub index: usize,
    pub operation_type: String,
    pub source_account: Option<String>,
    pub contract_id: Option<String>,
    pub function_name: Option<String>,
    pub arguments: Vec<DecodedArgument>,
    pub return_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectReport {
    pub tx_hash: String,
    pub status: String,
    pub network: String,
    pub ledger_sequence: Option<u32>,
    pub latest_ledger: u32,
    pub created_at: Option<String>,
    pub application_order: Option<u32>,
    pub source_account: Option<String>,
    pub fee: FeeBreakdown,
    pub resources: ResourceSummary,
    pub operations: Vec<OperationInfo>,
    pub return_value: Option<String>,
    pub auth_entries: Vec<AuthChain>,
}

pub async fn run(args: &InspectArgs, config: &NetworkConfig) -> Result<()> {
    let client = SorobanRpcClient::new(config);
    let tx_data = client
        .get_transaction(&args.tx_hash)
        .await
        .with_context(|| format!("Failed to fetch transaction {}", args.tx_hash))?;

    let report = build_inspect_report(&args.tx_hash, config, &tx_data)?;
    println!(
        "{}",
        render_inspect_report(&report, args.output.unwrap_or_default())
    );
    Ok(())
}

pub fn build_inspect_report(
    tx_hash: &str,
    config: &NetworkConfig,
    tx_data: &GetTransactionResponse,
) -> Result<InspectReport> {
    if tx_data.status == TransactionStatus::NotFound {
        return Err(anyhow!(
            "Transaction not found: {tx_hash} (network: {})",
            config.network
        ));
    }

    let envelope_xdr = tx_data
        .envelope_xdr
        .as_deref()
        .ok_or_else(|| anyhow!("Transaction envelope XDR is missing from getTransaction"))?;
    let envelope = TransactionEnvelope::from_xdr_base64(envelope_xdr)
        .map_err(|error| anyhow!("Failed to decode transaction envelope XDR: {error}"))?;
    let tx = extract_transaction(&envelope)?;

    let soroban_meta = decode_soroban_meta(tx_data)?;
    let return_value = soroban_meta
        .as_ref()
        .map(|meta| scval_to_readable_string(&meta.return_value));

    let invoke_count = tx
        .operations
        .iter()
        .filter(|operation| matches!(operation.body, OperationBody::InvokeHostFunction(_)))
        .count();

    let decoder = FunctionCallDecoder::new();
    let mut operations = Vec::with_capacity(tx.operations.len());
    let mut auth_entries = Vec::new();
    for (index, operation) in tx.operations.iter().enumerate() {
        operations.push(decode_operation(
            index,
            operation,
            &decoder,
            return_value.as_deref(),
            invoke_count == 1,
            &mut auth_entries,
        ));
    }

    let mut tx_json = serde_json::to_value(tx_data).unwrap_or(serde_json::Value::Null);
    if let Some(object) = tx_json.as_object_mut() {
        object.insert("hash".to_string(), serde_json::json!(tx_hash));
    }

    let fee = analyze_fee_breakdown(&tx_json);
    let resource_meta = TransactionResultMeta::from_tx_data(&tx_json);
    let mut resources = ResourceSummary {
        cpu_instructions_used: resource_meta.resources_consumed.cpu_instructions,
        cpu_instructions_limit: resource_meta.resources_allocated.cpu_instructions,
        memory_bytes_used: resource_meta.resources_consumed.memory_bytes,
        memory_bytes_limit: resource_meta.resources_allocated.memory_bytes,
        read_bytes: resource_meta.resources_consumed.read_bytes,
        read_bytes_limit: resource_meta.resources_allocated.read_bytes,
        write_bytes: resource_meta.resources_consumed.write_bytes,
    };
    if let TransactionExt::V1(soroban_data) = &tx.ext {
        let allocated = &soroban_data.resources;
        resources.cpu_instructions_limit =
            u64::from(allocated.instructions).max(resources.cpu_instructions_limit);
        resources.read_bytes_limit =
            u64::from(allocated.read_bytes).max(resources.read_bytes_limit);
    }

    Ok(InspectReport {
        tx_hash: tx_hash.to_string(),
        status: status_label(&tx_data.status).to_string(),
        network: config.network.to_string(),
        ledger_sequence: tx_data.ledger,
        latest_ledger: tx_data.latest_ledger,
        created_at: tx_data.created_at.clone(),
        application_order: tx_data.application_order,
        source_account: Some(muxed_account_to_strkey(&tx.source_account)),
        fee,
        resources,
        operations,
        return_value,
        auth_entries,
    })
}

fn extract_transaction(envelope: &TransactionEnvelope) -> Result<&Transaction> {
    match envelope {
        TransactionEnvelope::Tx(TransactionV1Envelope { tx, .. }) => Ok(tx),
        TransactionEnvelope::TxFeeBump(fee_bump) => match &fee_bump.tx.inner_tx {
            FeeBumpTransactionInnerTx::Tx(TransactionV1Envelope { tx, .. }) => Ok(tx),
        },
        TransactionEnvelope::TxV0(_) => Err(anyhow!(
            "Transaction envelope is a pre-Soroban V0 envelope and cannot invoke a host function"
        )),
    }
}

fn decode_soroban_meta(tx_data: &GetTransactionResponse) -> Result<Option<SorobanTransactionMeta>> {
    let Some(meta_xdr) = tx_data.result_meta_xdr.as_deref() else {
        return Ok(None);
    };

    let meta = TransactionMeta::from_xdr_base64(meta_xdr)
        .map_err(|error| anyhow!("Failed to decode result meta XDR: {error}"))?;
    Ok(match meta {
        TransactionMeta::V3(meta) => meta.soroban_meta,
        TransactionMeta::V0(_) | TransactionMeta::V1(_) | TransactionMeta::V2(_) => None,
    })
}

fn decode_operation(
    index: usize,
    operation: &Operation,
    decoder: &FunctionCallDecoder,
    return_value: Option<&str>,
    attach_return: bool,
    auth_entries: &mut Vec<AuthChain>,
) -> OperationInfo {
    let source_account = operation
        .source_account
        .as_ref()
        .map(muxed_account_to_strkey);
    let operation_type = operation.body.name().to_string();

    let OperationBody::InvokeHostFunction(invoke) = &operation.body else {
        return OperationInfo {
            index,
            operation_type,
            source_account,
            contract_id: None,
            function_name: None,
            arguments: Vec::new(),
            return_value: None,
        };
    };

    for entry in invoke.auth.iter() {
        auth_entries.push(AuthChain::from_entry(entry));
    }

    match &invoke.host_function {
        HostFunction::InvokeContract(args) => {
            let contract_id =
                scval_to_readable_string(&ScVal::Address(args.contract_address.clone()));
            let function_name = args.function_name.to_string();
            let decoded = decoder.decode(&function_name, args.args.as_ref(), None, None, None);

            OperationInfo {
                index,
                operation_type: "InvokeHostFunction".to_string(),
                source_account,
                contract_id: Some(contract_id),
                function_name: Some(function_name),
                arguments: decoded.arguments,
                return_value: if attach_return {
                    return_value.map(str::to_string)
                } else {
                    None
                },
            }
        }
        host_function => OperationInfo {
            index,
            operation_type: "InvokeHostFunction".to_string(),
            source_account,
            contract_id: None,
            function_name: Some(host_function.name().to_string()),
            arguments: Vec::new(),
            return_value: if attach_return {
                return_value.map(str::to_string)
            } else {
                None
            },
        },
    }
}

fn status_label(status: &TransactionStatus) -> &'static str {
    match status {
        TransactionStatus::Success => "SUCCESS",
        TransactionStatus::NotFound => "NOT_FOUND",
        TransactionStatus::Failed => "FAILED",
    }
}

fn muxed_account_to_strkey(account: &MuxedAccount) -> String {
    match account {
        MuxedAccount::Ed25519(key) => stellar_strkey::ed25519::PublicKey(key.0).to_string(),
        MuxedAccount::MuxedEd25519(muxed) => stellar_strkey::ed25519::MuxedAccount {
            ed25519: muxed.ed25519.0,
            id: muxed.id,
        }
        .to_string(),
    }
}

pub fn render_inspect_report(report: &InspectReport, output: InspectOutput) -> String {
    match output {
        InspectOutput::Human => render_inspect_human(report),
        InspectOutput::Json => serde_json::to_string_pretty(report)
            .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}")),
    }
}

pub fn render_inspect_human(report: &InspectReport) -> String {
    let mut out = String::new();

    let _ = writeln!(out, "Transaction: {}", report.tx_hash);
    let _ = writeln!(out, "Status:      {}", report.status);
    let _ = writeln!(out, "Network:     {}", report.network);
    match report.ledger_sequence {
        Some(ledger) => {
            let _ = writeln!(out, "Ledger:      {ledger}");
        }
        None => {
            let _ = writeln!(out, "Ledger:      unknown");
        }
    }
    if let Some(source) = &report.source_account {
        let _ = writeln!(out, "Source:      {source}");
    }
    if let Some(created_at) = &report.created_at {
        let _ = writeln!(out, "Created At:  {created_at}");
    }

    let _ = writeln!(
        out,
        "Fee:         charged={} inclusion={} resource={} bid={}",
        report.fee.total_charged_fee,
        report.fee.inclusion_fee,
        report.fee.resource_fee,
        report
            .fee
            .bid_fee
            .map_or_else(|| "n/a".to_string(), |fee| fee.to_string())
    );

    let _ = writeln!(
        out,
        "Resources:   CPU {}/{}  Memory {}/{}  Reads {}  Writes {}",
        report.resources.cpu_instructions_used,
        report.resources.cpu_instructions_limit,
        report.resources.memory_bytes_used,
        report.resources.memory_bytes_limit,
        report.resources.read_bytes,
        report.resources.write_bytes
    );

    if let Some(return_value) = &report.return_value {
        let _ = writeln!(out, "Return:      {return_value}");
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Operations ({}):", report.operations.len());
    if report.operations.is_empty() {
        let _ = writeln!(out, "  (none)");
    }
    for operation in &report.operations {
        let target = match (&operation.contract_id, &operation.function_name) {
            (Some(contract), Some(function)) => format!("{contract}.{function}"),
            (None, Some(function)) => function.clone(),
            (Some(contract), None) => contract.clone(),
            (None, None) => operation.operation_type.clone(),
        };
        let _ = writeln!(
            out,
            "  {}. {} {target}",
            operation.index + 1,
            operation.operation_type
        );
        for argument in &operation.arguments {
            let _ = writeln!(out, "     {}: {}", argument.name, argument.formatted);
        }
        if let Some(return_value) = &operation.return_value {
            let _ = writeln!(out, "     return: {return_value}");
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Authorization Entries ({}):",
        report.auth_entries.len()
    );
    if report.auth_entries.is_empty() {
        let _ = writeln!(out, "  (none)");
    }
    for (index, chain) in report.auth_entries.iter().enumerate() {
        let credential = match &chain.credential {
            AuthCredential::SourceAccount => "source account".to_string(),
            AuthCredential::Address(credentials) => format!(
                "{} {} (signed: {}, expires at ledger: {})",
                credentials.auth_type,
                credentials.address,
                credentials.signed,
                credentials.signature_expiration_ledger
            ),
        };
        let _ = writeln!(out, "  [{}] {credential}", index + 1);
        for invocation in &chain.invocations {
            let indent = "  ".repeat(invocation.depth + 2);
            let _ = writeln!(out, "{indent}-> {}", invocation.target);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> InspectReport {
        InspectReport {
            tx_hash: "abc123".to_string(),
            status: "SUCCESS".to_string(),
            network: "testnet".to_string(),
            ledger_sequence: Some(42),
            latest_ledger: 100,
            created_at: None,
            application_order: Some(1),
            source_account: Some("GABC".to_string()),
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
                    value: serde_json::json!(10),
                    formatted: "10".to_string(),
                }],
                return_value: Some("true".to_string()),
            }],
            return_value: Some("true".to_string()),
            auth_entries: Vec::new(),
        }
    }

    #[test]
    fn human_output_includes_metadata_operations_and_arguments() {
        let rendered = render_inspect_report(&sample_report(), InspectOutput::Human);
        assert!(rendered.contains("Transaction: abc123"));
        assert!(rendered.contains("CABC.transfer"));
        assert!(rendered.contains("amount: 10"));
        assert!(rendered.contains("return: true"));
        assert!(rendered.contains("Authorization Entries (0)"));
    }

    #[test]
    fn json_output_round_trips_report_fields() {
        let rendered = render_inspect_report(&sample_report(), InspectOutput::Json);
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(parsed["tx_hash"], "abc123");
        assert_eq!(parsed["operations"][0]["function_name"], "transfer");
        assert_eq!(parsed["operations"][0]["arguments"][0]["name"], "amount");
    }
}
