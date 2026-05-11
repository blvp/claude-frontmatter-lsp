/// Names of well-known tools that can appear in `allowed-tools`, `tools`, or `disallowedTools`.
/// The list does not include parameterized forms (e.g. `Bash(git *)`); completion handles those
/// as snippet variants.
#[allow(dead_code)] // used in Task 15+ (completion)
pub const KNOWN_TOOLS: &[&str] = &[
    // File I/O
    "Read",
    "Write",
    "Edit",
    "NotebookEdit",
    // Search / shell
    "Bash",
    "Grep",
    "Glob",
    // Web
    "WebFetch",
    "WebSearch",
    // Orchestration
    "Skill",
    "Agent",
    "Task",
    // Permissions / planning meta-tools
    "ExitPlanMode",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_unique() {
        let mut seen = std::collections::HashSet::new();
        for t in KNOWN_TOOLS {
            assert!(seen.insert(*t), "duplicate tool name: {t}");
        }
    }

    #[test]
    fn includes_core_tools() {
        for required in ["Read", "Write", "Edit", "Bash", "Skill"] {
            assert!(KNOWN_TOOLS.contains(&required), "{required} missing");
        }
    }
}
