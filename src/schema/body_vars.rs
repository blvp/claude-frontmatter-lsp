use super::BodyVarDef;

pub const BUILTIN: &[BodyVarDef] = &[
    BodyVarDef {
        name: "$ARGUMENTS",
        matcher: "ARGUMENTS",
        description_md: "All arguments passed when invoking the skill. If `$ARGUMENTS` is not present in the body, the arguments are appended as `ARGUMENTS: <value>`.",
    },
    BodyVarDef {
        name: "$ARGUMENTS[N]",
        matcher: "ARGUMENTS[",
        description_md: "Access a specific argument by 0-based index, e.g. `$ARGUMENTS[0]` for the first argument.",
    },
    // The `matcher` value "0" is a sentinel: completion handlers treat it as
    // "match any single ASCII digit" (so $0, $1, $2 … all map to this entry).
    // See src/completion.rs (Task 15).
    BodyVarDef {
        name: "$N",
        matcher: "0",
        description_md: "Shorthand for `$ARGUMENTS[N]` (use `$0`, `$1`, …).",
    },
    BodyVarDef {
        name: "${CLAUDE_SESSION_ID}",
        matcher: "{CLAUDE_SESSION_ID}",
        description_md: "The current session ID. Useful for logging, session-specific files, or correlating output across sessions.",
    },
    BodyVarDef {
        name: "${CLAUDE_EFFORT}",
        matcher: "{CLAUDE_EFFORT}",
        description_md: "The current effort level: `low`, `medium`, `high`, `xhigh`, or `max`.",
    },
    BodyVarDef {
        name: "${CLAUDE_SKILL_DIR}",
        matcher: "{CLAUDE_SKILL_DIR}",
        description_md: "The directory containing the skill's `SKILL.md`. Use in bash injections to reference bundled scripts regardless of the user's cwd.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_documented_builtins() {
        let names: Vec<&str> = BUILTIN.iter().map(|v| v.name).collect();
        for required in [
            "$ARGUMENTS",
            "$ARGUMENTS[N]",
            "$N",
            "${CLAUDE_SESSION_ID}",
            "${CLAUDE_EFFORT}",
            "${CLAUDE_SKILL_DIR}",
        ] {
            assert!(names.contains(&required), "{required} missing from BUILTIN");
        }
    }
}
