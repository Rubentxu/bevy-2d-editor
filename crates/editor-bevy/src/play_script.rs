//! Historical script-token grammar shared by the `play-scene` and
//! `play-window` binaries (TASK-659, antecedent TASK-637).
//!
//! Both binaries feed one [`TickInput`] per script token to the
//! shared runtime — `play-scene` always, `play-window` in its
//! `--headless` mode — and must translate every token to the same
//! sequence, historical aliases included, and reject an unknown
//! token with the same detail. That grammar lives here exactly
//! once; each binary keeps only its own argument reading (and the
//! file reading behind `--script`).

use gameplay_runtime::TickInput;

/// One scripted action: a tick input, or a match restart
/// (`HeadlessRunner::restart` / `restore_match_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptAction {
    Tick(TickInput),
    Restart,
}

/// Translate one script token (case-insensitive) to its action:
///
/// - `L` / `LEFT` — left; `R` / `RIGHT` — right; `J` / `JUMP` — jump
/// - `RJ` — right+jump; `LJ` — left+jump
/// - `.` / `-` / `NONE` — no input
/// - `RESTART` — restore the initial match state
pub fn parse_token(token: &str) -> Result<ScriptAction, String> {
    match token.to_ascii_uppercase().as_str() {
        "L" | "LEFT" => Ok(ScriptAction::Tick(TickInput::LEFT)),
        "R" | "RIGHT" => Ok(ScriptAction::Tick(TickInput::RIGHT)),
        "J" | "JUMP" => Ok(ScriptAction::Tick(TickInput::JUMP)),
        "RJ" => Ok(ScriptAction::Tick(TickInput {
            left: false,
            right: true,
            jump: true,
        })),
        "LJ" => Ok(ScriptAction::Tick(TickInput {
            left: true,
            right: false,
            jump: true,
        })),
        "." | "-" | "NONE" => Ok(ScriptAction::Tick(TickInput::NONE)),
        "RESTART" => Ok(ScriptAction::Restart),
        other => Err(format!("unknown script token `{other}`")),
    }
}

/// Parse a whole script text: whitespace- or comma-separated
/// tokens, empty fragments and `#` comment lines skipped.
pub fn parse_script(text: &str) -> Result<Vec<ScriptAction>, String> {
    let mut actions = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',') {
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        actions.push(parse_token(raw)?);
    }
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tokens_and_historical_aliases() {
        let cases = [
            ("L", ScriptAction::Tick(TickInput::LEFT)),
            ("LEFT", ScriptAction::Tick(TickInput::LEFT)),
            ("left", ScriptAction::Tick(TickInput::LEFT)),
            ("R", ScriptAction::Tick(TickInput::RIGHT)),
            ("RIGHT", ScriptAction::Tick(TickInput::RIGHT)),
            ("right", ScriptAction::Tick(TickInput::RIGHT)),
            ("J", ScriptAction::Tick(TickInput::JUMP)),
            ("JUMP", ScriptAction::Tick(TickInput::JUMP)),
            ("jump", ScriptAction::Tick(TickInput::JUMP)),
            (
                "RJ",
                ScriptAction::Tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
            ),
            (
                "rj",
                ScriptAction::Tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
            ),
            (
                "LJ",
                ScriptAction::Tick(TickInput {
                    left: true,
                    right: false,
                    jump: true,
                }),
            ),
            (".", ScriptAction::Tick(TickInput::NONE)),
            ("-", ScriptAction::Tick(TickInput::NONE)),
            ("NONE", ScriptAction::Tick(TickInput::NONE)),
            ("none", ScriptAction::Tick(TickInput::NONE)),
            ("RESTART", ScriptAction::Restart),
            ("restart", ScriptAction::Restart),
        ];
        for (token, expected) in cases {
            assert_eq!(parse_token(token).unwrap(), expected, "token `{token}`");
        }
    }

    #[test]
    fn unknown_token_error_names_the_uppercased_token() {
        assert_eq!(
            parse_token("TELEPORT").unwrap_err(),
            "unknown script token `TELEPORT`"
        );
        assert_eq!(
            parse_token("teleport").unwrap_err(),
            "unknown script token `TELEPORT`"
        );
    }

    #[test]
    fn script_splits_on_whitespace_and_commas_and_skips_comments() {
        assert_eq!(
            parse_script("L,R RJ\nLJ . - NONE RESTART #heading\n").unwrap(),
            [
                ScriptAction::Tick(TickInput::LEFT),
                ScriptAction::Tick(TickInput::RIGHT),
                ScriptAction::Tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
                ScriptAction::Tick(TickInput {
                    left: true,
                    right: false,
                    jump: true,
                }),
                ScriptAction::Tick(TickInput::NONE),
                ScriptAction::Tick(TickInput::NONE),
                ScriptAction::Tick(TickInput::NONE),
                ScriptAction::Restart,
            ]
        );
        assert_eq!(
            parse_script("L BOGUS").unwrap_err(),
            "unknown script token `BOGUS`"
        );
    }
}
