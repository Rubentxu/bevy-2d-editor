//! `cli_flags` — the subcommand + `--flag value` argv parser
//! shared by the batch CLIs whose usage errors coincide
//! (TASK-718): `doctor_cli`, `doctor::game_plan_cli` and
//! `playtest_cli` previously carried three byte-identical
//! copies. `editor-build-cli` keeps its own parser: its
//! errors append the usage line and it additionally knows
//! the valueless `--force` flag and per-command allowed
//! options, so its options/errors do not coincide.

use std::collections::HashMap;

/// Parse `args` (program name excluded) as
/// `<command> [--flag value ...]`. `usage` is reported
/// verbatim when `args` is empty; the unexpected-argument
/// and missing-value diagnostics are the shared ones every
/// consumer previously emitted inline.
pub(crate) fn parse_command_opts(
    args: &[String],
    usage: &str,
) -> Result<(String, HashMap<String, String>), String> {
    let Some(command) = args.first() else {
        return Err(usage.to_string());
    };
    let mut opts: HashMap<String, String> = HashMap::new();
    let mut i = 1;
    while i < args.len() {
        let flag = &args[i];
        if !flag.starts_with("--") {
            return Err(format!(
                "unexpected argument '{flag}' (expected --flag value)"
            ));
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("missing value for {flag}"))?;
        opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
        i += 2;
    }
    Ok((command.clone(), opts))
}
