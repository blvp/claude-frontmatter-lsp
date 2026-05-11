/// Names of well-known tools that can appear in `allowed-tools`, `tools`, or `disallowedTools`.
/// The list does not include parameterized forms (e.g. `Bash(git *)`); completion handles those
/// as snippet variants.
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
