use grat_core::decode::auth::{AuthChain, AuthCredential};
use grat_core::types::trace::{ContractInvocation, ExecutionTrace};
use std::fmt::Write;

mod icons {
    pub const CONTRACT: &str = "📄";
    pub const FUNCTION: &str = "⚡";
    pub const AUTH_REQUIRED: &str = "🔒";
    pub const AUTH_PROVIDED: &str = "✅";
    pub const AUTH_MISSING: &str = "❌";
    pub const SUB_INVOCATION: &str = "🔗";
    pub const ERROR: &str = "❗";
    pub const SUCCESS: &str = "✨";
}

#[allow(dead_code)]
mod box_chars {
    pub const VERTICAL: &str = "│";
    pub const HORIZONTAL: &str = "─";
    pub const TOP_RIGHT: &str = "└";
    pub const CROSS: &str = "├";
    pub const VERTICAL_RIGHT: &str = "├";
}

pub fn render_auth_tree(trace: &ExecutionTrace) -> anyhow::Result<String> {
    let mut output = String::new();

    writeln!(output, "{} Authorization Tree", icons::CONTRACT)?;
    writeln!(output, "Transaction: {}", trace.tx_hash)?;
    writeln!(
        output,
        "Network: {} | Ledger: {}",
        trace.network, trace.ledger_sequence
    )?;
    writeln!(output)?;

    if !trace.auth_chains.is_empty() {
        writeln!(output, "Authorization credentials:")?;
        render_auth_chains(&mut output, &trace.auth_chains)?;
        writeln!(output)?;
    }

    for (i, invocation) in trace.invocations.iter().enumerate() {
        let is_last = i == trace.invocations.len().saturating_sub(1);
        render_invocation(&mut output, invocation, "", is_last, &trace.auth_chains)?;
    }

    Ok(output)
}

fn matching_chains<'a>(
    chains: &'a [AuthChain],
    invocation: &ContractInvocation,
) -> Vec<&'a AuthChain> {
    chains
        .iter()
        .filter(|chain| {
            chain.invocations.iter().any(|entry| {
                entry.contract.as_deref() == Some(invocation.contract_id.as_str())
                    && entry.function.as_deref() == Some(invocation.function_name.as_str())
            })
        })
        .collect()
}

fn credential_description(credential: &AuthCredential) -> String {
    match credential {
        AuthCredential::SourceAccount => "Credential: Source Account".to_string(),
        AuthCredential::Address(address) => format!(
            "Credential: {} | Signer: {} | nonce: {} | expiration ledger: {} | signature: {}",
            address.auth_type,
            address.address,
            address.nonce,
            address.signature_expiration_ledger,
            if address.signed {
                "present (not verified locally)"
            } else {
                "missing"
            }
        ),
    }
}

fn authorization_details(chains: &[AuthChain], invocation: &ContractInvocation) -> Vec<String> {
    let matching = matching_chains(chains, invocation);
    if matching.is_empty() {
        return vec![
            "No recorded authorization entries for this invocation (authorization evidence unavailable)"
                .to_string(),
        ];
    }

    let mut details = Vec::new();
    for chain in matching {
        details.push(credential_description(&chain.credential));
        match &chain.credential {
            AuthCredential::SourceAccount => {
                details.push("Verification: implicit through source account".to_string());
            }
            AuthCredential::Address(_) => {
                details.push(
                    "Verification: unavailable (signatures are not verified locally)".to_string(),
                );
            }
        }
        for entry in &chain.invocations {
            details.push(format!(
                "Authorizes depth {}: {}",
                entry.depth, entry.target
            ));
        }
    }
    details
}

fn render_invocation(
    output: &mut String,
    invocation: &ContractInvocation,
    prefix: &str,
    is_last: bool,
    chains: &[AuthChain],
) -> anyhow::Result<()> {
    let current_prefix = if prefix.is_empty() { "" } else { prefix };
    let connector = if is_last {
        box_chars::TOP_RIGHT
    } else {
        box_chars::VERTICAL_RIGHT
    };
    let child_prefix = if is_last { "    " } else { "│   " };

    let status_icon = if invocation.is_error {
        icons::ERROR
    } else {
        icons::SUCCESS
    };
    writeln!(
        output,
        "{}{}{} {} {}::{}",
        current_prefix,
        connector,
        box_chars::HORIZONTAL,
        status_icon,
        invocation.contract_id,
        invocation.function_name
    )?;

    if !invocation.arguments.is_empty() {
        let args_connector = if is_last { "    " } else { "│   " };
        writeln!(
            output,
            "{}{}├─ {} Arguments:",
            current_prefix,
            args_connector,
            icons::FUNCTION
        )?;
        for (i, arg) in invocation.arguments.iter().enumerate() {
            let arg_is_last = i == invocation.arguments.len().saturating_sub(1);
            let arg_connector = if arg_is_last {
                box_chars::TOP_RIGHT
            } else {
                box_chars::VERTICAL_RIGHT
            };
            writeln!(
                output,
                "{current_prefix}{args_connector}│  {arg_connector} {arg}"
            )?;
        }
    }

    let auth_prefix = format!("{current_prefix}{child_prefix}");
    writeln!(
        output,
        "{}├─ {} Authorization:",
        auth_prefix,
        icons::AUTH_REQUIRED
    )?;
    let details = authorization_details(chains, invocation);
    for (index, detail) in details.iter().enumerate() {
        let connector = if index == details.len().saturating_sub(1) {
            box_chars::TOP_RIGHT
        } else {
            box_chars::VERTICAL_RIGHT
        };
        writeln!(output, "{auth_prefix}│  {connector} {detail}")?;
    }

    writeln!(output, "{auth_prefix}├─ ⚡ Resources:")?;
    writeln!(
        output,
        "{}│  └─ CPU: {} instructions",
        auth_prefix, invocation.total_cpu_instructions
    )?;
    writeln!(
        output,
        "{}│  └─ Memory: {} bytes",
        auth_prefix, invocation.total_memory_bytes
    )?;

    if invocation.sub_invocations.is_empty() {
        writeln!(output, "{auth_prefix}└─ (no sub-invocations)")?;
    } else {
        writeln!(
            output,
            "{}└─ {} Sub-invocations:",
            auth_prefix,
            icons::SUB_INVOCATION
        )?;
        for (i, sub_invocation) in invocation.sub_invocations.iter().enumerate() {
            let sub_is_last = i == invocation.sub_invocations.len().saturating_sub(1);
            let sub_prefix = format!("{auth_prefix}│  ");
            render_invocation(output, sub_invocation, &sub_prefix, sub_is_last, chains)?;
        }
    }

    Ok(())
}

pub fn render_auth_only(trace: &ExecutionTrace) -> anyhow::Result<String> {
    let mut output = String::new();

    writeln!(output, "{} Authorization Structure", icons::AUTH_REQUIRED)?;
    writeln!(output, "Transaction: {}", trace.tx_hash)?;
    writeln!(output)?;

    if !trace.auth_chains.is_empty() {
        render_auth_chains(&mut output, &trace.auth_chains)?;
        writeln!(output)?;
    } else {
        writeln!(output, "(no authorization entries)")?;
        writeln!(output)?;
    }

    for (i, invocation) in trace.invocations.iter().enumerate() {
        let is_last = i == trace.invocations.len().saturating_sub(1);
        render_auth_invocation(&mut output, invocation, "", is_last, &trace.auth_chains)?;
    }

    Ok(output)
}

fn render_auth_chains(output: &mut String, chains: &[AuthChain]) -> anyhow::Result<()> {
    for (chain_index, chain) in chains.iter().enumerate() {
        writeln!(
            output,
            "{}{}",
            if chain_index == 0 {
                "├─ "
            } else {
                "├─ "
            },
            match &chain.credential {
                AuthCredential::SourceAccount => "Credential: Source Account".to_string(),
                AuthCredential::Address(credential) => format!(
                    "Credential: {} | Signer: {} | nonce: {} | expiration ledger: {} | signed: {}",
                    credential.auth_type,
                    credential.address,
                    credential.nonce,
                    credential.signature_expiration_ledger,
                    credential.signed
                ),
            }
        )?;

        for invocation in &chain.invocations {
            writeln!(
                output,
                "{}  └─ depth {}: {}",
                "│   ".repeat(invocation.depth),
                invocation.depth,
                invocation.target
            )?;
        }
    }
    Ok(())
}

fn render_auth_invocation(
    output: &mut String,
    invocation: &ContractInvocation,
    prefix: &str,
    is_last: bool,
    chains: &[AuthChain],
) -> anyhow::Result<()> {
    let connector = if is_last {
        box_chars::TOP_RIGHT
    } else {
        box_chars::VERTICAL_RIGHT
    };
    let child_prefix = if is_last { "    " } else { "│   " };

    let auth_status = if matching_chains(chains, invocation).is_empty() {
        icons::AUTH_MISSING
    } else {
        icons::AUTH_PROVIDED
    };
    writeln!(
        output,
        "{}{}{} {} {}::{}",
        prefix,
        connector,
        box_chars::HORIZONTAL,
        auth_status,
        invocation.contract_id,
        invocation.function_name
    )?;

    let auth_prefix = format!("{prefix}{child_prefix}");

    writeln!(
        output,
        "{}├─ {} Recorded authorization:",
        auth_prefix,
        icons::AUTH_REQUIRED
    )?;
    let details = authorization_details(chains, invocation);
    for (index, detail) in details.iter().enumerate() {
        let connector = if index == details.len().saturating_sub(1) {
            box_chars::TOP_RIGHT
        } else {
            box_chars::VERTICAL_RIGHT
        };
        writeln!(output, "{auth_prefix}│  {connector} {detail}")?;
    }

    if invocation.sub_invocations.is_empty() {
        writeln!(output, "{auth_prefix}└─ (no additional auth requirements)")?;
    } else {
        writeln!(
            output,
            "{}└─ {} Cross-contract calls:",
            auth_prefix,
            icons::SUB_INVOCATION
        )?;
        for (i, sub_invocation) in invocation.sub_invocations.iter().enumerate() {
            let sub_is_last = i == invocation.sub_invocations.len().saturating_sub(1);
            let sub_prefix = format!("{auth_prefix}│  ");
            render_auth_invocation(output, sub_invocation, &sub_prefix, sub_is_last, chains)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use grat_core::types::trace::ContractInvocation;

    #[test]
    fn test_render_simple_auth_tree() {
        let invocation = ContractInvocation {
            trace_id: grat_core::types::trace::TraceId::new(),
            contract_id: "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC".to_string(),
            function_name: "transfer".to_string(),
            arguments: vec![
                "from: G...".to_string(),
                "to: G...".to_string(),
                "amount: 100".to_string(),
            ],
            return_value: Some("Success".to_string()),
            host_calls: vec![],
            sub_invocations: vec![],
            total_cpu_instructions: 1500000,
            total_memory_bytes: 50000,
            is_error: false,
        };

        let trace = ExecutionTrace {
            tx_hash: "abcd1234...".to_string(),
            ledger_sequence: 12345,
            network: "testnet".to_string(),
            invocations: vec![invocation],
            state_diff: Default::default(),
            resource_profile: Default::default(),
            diagnostic_events: vec![],
            auth_chains: vec![],
        };

        let result = render_auth_tree(&trace).unwrap();
        assert!(result.contains("Authorization Tree"));
        assert!(result.contains("transfer"));
        assert!(result.contains("✨"));
    }

    #[test]
    fn test_render_nested_auth_tree() {
        let sub_invocation = ContractInvocation {
            trace_id: grat_core::types::trace::TraceId::new(),
            contract_id: "SUB123...".to_string(),
            function_name: "approve".to_string(),
            arguments: vec!["spender: G...".to_string(), "amount: 50".to_string()],
            return_value: Some("Success".to_string()),
            host_calls: vec![],
            sub_invocations: vec![],
            total_cpu_instructions: 800000,
            total_memory_bytes: 25000,
            is_error: false,
        };

        let main_invocation = ContractInvocation {
            trace_id: grat_core::types::trace::TraceId::new(),
            contract_id: "MAIN456...".to_string(),
            function_name: "execute".to_string(),
            arguments: vec!["target: SUB123...".to_string()],
            return_value: Some("Success".to_string()),
            host_calls: vec![],
            sub_invocations: vec![sub_invocation],
            total_cpu_instructions: 2000000,
            total_memory_bytes: 75000,
            is_error: false,
        };

        let trace = ExecutionTrace {
            tx_hash: "nested789...".to_string(),
            ledger_sequence: 67890,
            network: "mainnet".to_string(),
            invocations: vec![main_invocation],
            state_diff: Default::default(),
            resource_profile: Default::default(),
            diagnostic_events: vec![],
            auth_chains: vec![],
        };

        let result = render_auth_tree(&trace).unwrap();
        assert!(result.contains("Sub-invocations"));
        assert!(result.contains("approve"));
        assert!(result.contains("🔗"));
    }
}
