//! Built-in string substitutions for skill and command bodies.
//!
//! Source: https://code.claude.com/docs/en/skills#available-string-substitutions
//! `$name` (from the `arguments:` frontmatter) is handled dynamically in completion.

use super::BodyVarDef;

pub const BUILTIN: &[BodyVarDef] = &[
    BodyVarDef {
        name: "$ARGUMENTS",
        matcher: "ARGUMENTS",
        description_md: "All arguments passed when invoking the skill, as typed. When no placeholder receives an argument, Claude Code appends them as `ARGUMENTS: <value>`.",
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
        description_md: "Shorthand for `$ARGUMENTS[N]`, such as `$0` for the first argument. Indexed arguments use shell-style quoting. A placeholder with no matching argument stays unchanged; escape a literal with `\\$1`.",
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
        description_md: "The directory containing the skill's `SKILL.md` (for plugin skills, the skill's subdirectory, not the plugin root). Also substituted in `allowed-tools` Bash rules.",
    },
    BodyVarDef {
        name: "${CLAUDE_PROJECT_DIR}",
        matcher: "{CLAUDE_PROJECT_DIR}",
        description_md: "The project root directory, the same path hooks and MCP servers receive as `CLAUDE_PROJECT_DIR`. Also substituted in `allowed-tools` Bash rules.",
    },
    BodyVarDef {
        name: "${CLAUDE_PLUGIN_ROOT}",
        matcher: "{CLAUDE_PLUGIN_ROOT}",
        description_md: "The plugin's installation directory. Substituted only in plugin skills.",
    },
    BodyVarDef {
        name: "${CLAUDE_PLUGIN_DATA}",
        matcher: "{CLAUDE_PLUGIN_DATA}",
        description_md: "The plugin's persistent data directory, which survives plugin updates. Substituted only in plugin skills.",
    },
];
