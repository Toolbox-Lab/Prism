use grat_core::types::trace::{ContractInvocation, ExecutionTrace};
use std::fmt::Write as _;

/// A display-oriented tree reconstructed from the flat list of contract
/// invocations captured during replay.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceTree {
    pub roots: Vec<TraceNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceNode {
    pub contract_id: String,
    pub function_name: String,
    pub arguments: Vec<String>,
    pub return_value: Option<String>,
    pub host_calls: Vec<String>,
    pub is_error: bool,
    pub children: Vec<TraceNode>,
}

impl TraceTree {
    pub fn from_invocations(invocations: &[ContractInvocation]) -> Self {
        Self {
            roots: invocations
                .iter()
                .map(TraceNode::from_invocation)
                .collect(),
        }
    }

    pub fn from_trace(trace: &ExecutionTrace) -> Self {
        Self::from_invocations(&trace.invocations)
    }

    /// Render the tree using box-drawing connectors and host-call annotations.
    pub fn render(&self) -> String {
        if self.roots.is_empty() {
            return "(no contract invocations captured)".to_string();
        }

        let mut lines = Vec::new();
        for (index, root) in self.roots.iter().enumerate() {
            root.render_into(&mut lines, "", index + 1 == self.roots.len(), true);
        }
        lines.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }
}

impl TraceNode {
    fn from_invocation(invocation: &ContractInvocation) -> Self {
        Self {
            contract_id: invocation.contract_id.clone(),
            function_name: invocation.function_name.clone(),
            arguments: invocation.arguments.clone(),
            return_value: invocation.return_value.clone(),
            host_calls: invocation
                .host_calls
                .iter()
                .map(|call| call.function_name.clone())
                .collect(),
            is_error: invocation.is_error,
            children: invocation
                .sub_invocations
                .iter()
                .map(Self::from_invocation)
                .collect(),
        }
    }

    fn label(&self) -> String {
        let mut label = format!(
            "{}.{}({})",
            self.contract_id,
            self.function_name,
            self.arguments.join(", ")
        );
        if let Some(return_value) = &self.return_value {
            let _ = write!(label, " -> {return_value}");
        }
        if self.is_error {
            label.push_str(" [ERROR]");
        }
        label
    }

    fn render_into(&self, lines: &mut Vec<String>, prefix: &str, is_last: bool, is_root: bool) {
        let branch = if is_root {
            ""
        } else if is_last {
            "└── "
        } else {
            "├── "
        };
        lines.push(format!("{prefix}{branch}{}", self.label()));

        let child_prefix = if is_root {
            String::new()
        } else if is_last {
            format!("{prefix}    ")
        } else {
            format!("{prefix}│   ")
        };

        let host_count = self.host_calls.len();
        for (index, call) in self.host_calls.iter().enumerate() {
            let last_line = index + 1 == host_count && self.children.is_empty();
            let connector = if last_line { "└── " } else { "├── " };
            lines.push(format!("{child_prefix}{connector}host:{call}"));
        }

        let child_count = self.children.len();
        for (index, child) in self.children.iter().enumerate() {
            child.render_into(
                lines,
                &child_prefix,
                index + 1 == child_count,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grat_core::types::trace::{HostFunctionCall, TraceId};

    fn invocation(
        contract: &str,
        function: &str,
        children: Vec<ContractInvocation>,
    ) -> ContractInvocation {
        ContractInvocation {
            trace_id: TraceId("trace".to_string()),
            contract_id: contract.to_string(),
            function_name: function.to_string(),
            arguments: vec!["1".to_string()],
            return_value: None,
            host_calls: vec![HostFunctionCall {
                function_name: "storage_get".to_string(),
                arguments: Vec::new(),
                return_value: None,
                cpu_instructions: 0,
                memory_bytes: 0,
                is_error: false,
                error: None,
            }],
            sub_invocations: children,
            total_cpu_instructions: 0,
            total_memory_bytes: 0,
            is_error: false,
        }
    }

    #[test]
    fn renders_nested_invocations_and_host_calls() {
        let tree = TraceTree::from_invocations(&[invocation(
            "CROOT",
            "swap",
            vec![invocation("CTOKEN", "transfer", Vec::new())],
        )]);

        let rendered = tree.render();
        assert!(rendered.contains("CROOT.swap(1)"));
        assert!(rendered.contains("host:storage_get"));
        assert!(rendered.contains("└── CTOKEN.transfer(1)"));
    }

    #[test]
    fn empty_tree_has_placeholder() {
        assert_eq!(
            TraceTree::default().render(),
            "(no contract invocations captured)"
        );
    }
}
