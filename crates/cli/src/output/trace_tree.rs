use crate::output::theme;
use grat_core::types::trace::{ContractInvocation, ExecutionTrace};
use termcolor::WriteColor;

mod tree_chars {
    pub const VERTICAL: &str = "│";
    pub const BRANCH: &str = "├──";
    pub const CORNER: &str = "└──";
    pub const SPACE: &str = "  ";
    pub const CONTINUE: &str = "│  ";
}

#[allow(dead_code)]
mod colors {
    use termcolor::{Color, ColorSpec, WriteColor};

    pub fn contract_id<W: WriteColor>(w: &mut W) {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Cyan)).set_bold(true);
        w.set_color(&spec).unwrap();
    }

    pub fn function_name<W: WriteColor>(w: &mut W) {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Green)).set_bold(true);
        w.set_color(&spec).unwrap();
    }

    pub fn error<W: WriteColor>(w: &mut W) {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Red)).set_bold(true);
        w.set_color(&spec).unwrap();
    }

    pub fn success<W: WriteColor>(w: &mut W) {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Green));
        w.set_color(&spec).unwrap();
    }

    pub fn warning<W: WriteColor>(w: &mut W) {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Yellow));
        w.set_color(&spec).unwrap();
    }

    pub fn reset<W: WriteColor>(w: &mut W) {
        w.reset().unwrap();
    }
}

pub fn render_contract_tree<W: WriteColor>(
    writer: &mut W,
    invocation: &ContractInvocation,
    prefix: &str,
    is_last: bool,
    depth: usize,
) -> std::io::Result<()> {
    let (connector, _next_prefix) = if is_last {
        (tree_chars::CORNER, prefix.to_string() + tree_chars::SPACE)
    } else {
        (
            tree_chars::BRANCH,
            prefix.to_string() + tree_chars::CONTINUE,
        )
    };

    write!(writer, "{}", prefix)?;
    write!(writer, "{}", connector)?;

    colors::contract_id(writer);
    write!(writer, "{}", invocation.contract_id)?;

    write!(writer, "::")?;

    colors::function_name(writer);
    write!(writer, "{}", invocation.function_name)?;

    colors::reset(writer);

    if invocation.is_error {
        colors::error(writer);
        write!(writer, " [ERROR]")?;
        colors::reset(writer);
    } else {
        colors::success(writer);
        write!(writer, " [OK]")?;
        colors::reset(writer);
    }

    write!(
        writer,
        " (CPU: {}, MEM: {})",
        format_cpu_usage(invocation.total_cpu_instructions),
        format_memory_usage(invocation.total_memory_bytes)
    )?;

    writeln!(writer)?;

    if !invocation.arguments.is_empty() {
        let args_prefix = if is_last {
            prefix.to_string() + tree_chars::SPACE
        } else {
            prefix.to_string() + tree_chars::CONTINUE
        };

        for (i, arg) in invocation.arguments.iter().enumerate() {
            let is_arg_last = i == invocation.arguments.len() - 1;
            let (arg_connector, _) = if is_arg_last {
                (tree_chars::CORNER, args_prefix.clone() + tree_chars::SPACE)
            } else {
                (
                    tree_chars::BRANCH,
                    args_prefix.clone() + tree_chars::CONTINUE,
                )
            };

            write!(writer, "{}{}📝 {}", args_prefix, arg_connector, arg)?;
            writeln!(writer)?;
        }
    }

    if !invocation.host_calls.is_empty() {
        let host_prefix = if is_last {
            prefix.to_string() + tree_chars::SPACE
        } else {
            prefix.to_string() + tree_chars::CONTINUE
        };

        for (i, host_call) in invocation.host_calls.iter().enumerate() {
            let is_host_last = i == invocation.host_calls.len() - 1;
            render_host_call(writer, host_call, &host_prefix, is_host_last)?;
        }
    }

    if !invocation.sub_invocations.is_empty() {
        let sub_prefix = if is_last {
            prefix.to_string() + tree_chars::SPACE
        } else {
            prefix.to_string() + tree_chars::CONTINUE
        };

        for (i, sub_invocation) in invocation.sub_invocations.iter().enumerate() {
            let is_sub_last = i == invocation.sub_invocations.len() - 1;
            render_contract_tree(writer, sub_invocation, &sub_prefix, is_sub_last, depth + 1)?;
        }
    }

    Ok(())
}

fn render_host_call<W: WriteColor>(
    writer: &mut W,
    host_call: &grat_core::types::trace::HostFunctionCall,
    prefix: &str,
    is_last: bool,
) -> std::io::Result<()> {
    let (connector, _) = if is_last {
        (tree_chars::CORNER, prefix.to_string() + tree_chars::SPACE)
    } else {
        (
            tree_chars::BRANCH,
            prefix.to_string() + tree_chars::CONTINUE,
        )
    };

    write!(writer, "{}", prefix)?;
    write!(writer, "{}", connector)?;

    colors::warning(writer);
    write!(writer, "🔧 {}", host_call.function_name)?;
    colors::reset(writer);

    if host_call.is_error {
        colors::error(writer);
        write!(writer, " [ERROR]")?;
        colors::reset(writer);
    }

    write!(
        writer,
        " (CPU: {}, MEM: {})",
        format_cpu_usage(host_call.cpu_instructions),
        format_memory_usage(host_call.memory_bytes)
    )?;

    writeln!(writer)?;

    if !host_call.arguments.is_empty() {
        let args_prefix = if is_last {
            prefix.to_string() + tree_chars::SPACE
        } else {
            prefix.to_string() + tree_chars::CONTINUE
        };

        for (i, arg) in host_call.arguments.iter().enumerate() {
            let is_arg_last = i == host_call.arguments.len() - 1;
            let (arg_connector, _) = if is_arg_last {
                (tree_chars::CORNER, args_prefix.clone() + tree_chars::SPACE)
            } else {
                (
                    tree_chars::BRANCH,
                    args_prefix.clone() + tree_chars::CONTINUE,
                )
            };

            write!(writer, "{}{}📝 {}", args_prefix, arg_connector, arg)?;
            writeln!(writer)?;
        }
    }

    if let Some(error) = &host_call.error {
        let error_prefix = if is_last {
            prefix.to_string() + tree_chars::SPACE
        } else {
            prefix.to_string() + tree_chars::CONTINUE
        };

        colors::error(writer);
        write!(writer, "{}{}❌ {}", error_prefix, tree_chars::CORNER, error)?;
        colors::reset(writer);
        writeln!(writer)?;
    }

    Ok(())
}

pub fn render_trace_tree<W: WriteColor>(
    writer: &mut W,
    trace: &ExecutionTrace,
) -> std::io::Result<()> {
    colors::contract_id(writer);
    write!(writer, "🔍 Execution Trace Tree")?;
    colors::reset(writer);
    writeln!(writer)?;

    writeln!(writer, "📋 Transaction: {}", trace.tx_hash)?;
    writeln!(writer, "🌐 Network: {}", trace.network)?;
    writeln!(writer, "📊 Ledger Sequence: {}", trace.ledger_sequence)?;
    writeln!(writer)?;

    colors::warning(writer);
    write!(writer, "📈 Resource Summary")?;
    colors::reset(writer);
    writeln!(writer)?;
    let cpu_percent = if trace.resource_profile.cpu_limit == 0 {
        "N/A".to_string()
    } else {
        format!(
            "{}%",
            (((trace.resource_profile.total_cpu as f64)
                / (trace.resource_profile.cpu_limit as f64))
                * 100.0) as u32
        )
    };
    let mem_percent = if trace.resource_profile.memory_limit == 0 {
        "N/A".to_string()
    } else {
        format!(
            "{}%",
            (((trace.resource_profile.total_memory as f64)
                / (trace.resource_profile.memory_limit as f64))
                * 100.0) as u32
        )
    };
    writeln!(
        writer,
        "   CPU: {}/{} ({})",
        format_cpu_usage(trace.resource_profile.total_cpu),
        format_cpu_usage(trace.resource_profile.cpu_limit),
        cpu_percent
    )?;
    writeln!(
        writer,
        "   Memory: {}/{} ({})",
        format_memory_usage(trace.resource_profile.total_memory),
        format_memory_usage(trace.resource_profile.memory_limit),
        mem_percent
    )?;
    writeln!(writer)?;

    if trace.invocations.is_empty() {
        writeln!(writer, "📭 No contract invocations found")?;
    } else {
        colors::function_name(writer);
        write!(writer, "🌳 Contract Call Stack")?;
        colors::reset(writer);
        writeln!(writer)?;

        for (i, invocation) in trace.invocations.iter().enumerate() {
            let is_last = i == trace.invocations.len() - 1;
            render_contract_tree(writer, invocation, "", is_last, 0)?;
        }
    }

    if !trace.resource_profile.warnings.is_empty() {
        writeln!(writer)?;
        colors::warning(writer);
        write!(writer, "⚠️  Warnings")?;
        colors::reset(writer);
        writeln!(writer)?;
        for warning in &trace.resource_profile.warnings {
            writeln!(writer, "   {}", warning)?;
        }
    }

    Ok(())
}

fn format_cpu_usage(cpu: u64) -> String {
    if cpu < 1_000 {
        format!("{} instr", cpu)
    } else if cpu < 1_000_000 {
        format!("{:.1}K instr", (cpu as f64) / 1_000.0)
    } else {
        format!("{:.1}M instr", (cpu as f64) / 1_000_000.0)
    }
}

fn format_memory_usage(bytes: u64) -> String {
    if bytes < 1_024 {
        format!("{} B", bytes)
    } else if bytes < 1_048_576 {
        format!("{:.1} KB", (bytes as f64) / 1_024.0)
    } else if bytes < 1_073_741_824 {
        format!("{:.1} MB", (bytes as f64) / 1_048_576.0)
    } else {
        format!("{:.1} GB", (bytes as f64) / 1_073_741_824.0)
    }
}

/// Renders the execution trace tree to a string. ANSI styling is included
/// only when colors are enabled, so `--no-color` produces plain text.
pub fn render_trace_tree_string(trace: &ExecutionTrace) -> std::io::Result<String> {
    let mut buffer = if theme::colors_enabled() {
        termcolor::Buffer::ansi()
    } else {
        termcolor::Buffer::no_color()
    };

    render_trace_tree(&mut buffer, trace)?;

    String::from_utf8(buffer.into_inner())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

pub fn print_trace_tree(trace: &ExecutionTrace) -> anyhow::Result<()> {
    print!("{}", render_trace_tree_string(trace)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use grat_core::types::trace::{
        ContractInvocation, ExecutionTrace, HostFunctionCall, ResourceProfile, StateDiff, TraceId,
    };
    use termcolor::Buffer;

    #[test]
    fn test_format_cpu_usage() {
        assert_eq!(format_cpu_usage(500), "500 instr");
        assert_eq!(format_cpu_usage(1500), "1.5K instr");
        assert_eq!(format_cpu_usage(2_500_000), "2.5M instr");
    }

    #[test]
    fn test_format_memory_usage() {
        assert_eq!(format_memory_usage(512), "512 B");
        assert_eq!(format_memory_usage(2048), "2.0 KB");
        assert_eq!(format_memory_usage(3_145_728), "3.0 MB");
    }

    #[test]
    fn test_render_simple_tree() {
        let invocation = ContractInvocation {
            trace_id: TraceId::new(),
            contract_id: "CB...123".to_string(),
            function_name: "transfer".to_string(),
            arguments: vec![
                "from: alice".to_string(),
                "to: bob".to_string(),
                "amount: 100".to_string(),
            ],
            return_value: Some("true".to_string()),
            host_calls: vec![],
            sub_invocations: vec![],
            total_cpu_instructions: 1500,
            total_memory_bytes: 2048,
            is_error: false,
        };

        let mut buffer = Buffer::no_color();
        render_contract_tree(&mut buffer, &invocation, "", true, 0).unwrap();

        let buffer = buffer.into_inner();
        let output = String::from_utf8_lossy(&buffer);
        assert!(output.contains("CB...123"));
        assert!(output.contains("transfer"));
        assert!(output.contains("[OK]"));
        assert!(output.contains("1.5K instr"));
        assert!(output.contains("2.0 KB"));
    }
}
