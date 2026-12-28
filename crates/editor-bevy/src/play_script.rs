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
//!
//! Comment semantics (TASK-685): a script is read line by line
//! and the first `#` in a line starts a comment that runs to the
//! end of that line, so `# avance inicial` contributes no tokens
//! at all. `#` may follow tokens on the same line (a trailing
//! comment) and may be glued to a token (`L#note` reads as `L`
//! plus comment); tokens before the `#` still count. No valid
//! token contains `#`, so the cut is unambiguous and needs no
//! quoting or escaping. The single expansion corpus shared with
//! the JS comparator lives in `play_script_corpus.json` at the
//! crate root; the tests below pin it to this parser and to
//! `SimulationRulesVersion::expand_token`.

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
/// tokens, empty fragments skipped, and comments skipped per
/// line — the first `#` in a line discards everything after it
/// on that line (see the module docs). Tokens before a trailing
/// `#` on the same line still count.
pub fn parse_script(text: &str) -> Result<Vec<ScriptAction>, String> {
    let mut actions = Vec::new();
    for line in text.lines() {
        let code = match line.find('#') {
            Some(hash) => &line[..hash],
            None => line,
        };
        for raw in code.split(|c: char| c.is_whitespace() || c == ',') {
            if raw.is_empty() {
                continue;
            }
            actions.push(parse_token(raw)?);
        }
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

    #[test]
    fn comment_runs_to_end_of_line() {
        let tick = |input: TickInput| ScriptAction::Tick(input);
        // The R25 probe case: words after `#` are comment text,
        // never orders (previously AVANCE/INICIAL leaked through).
        assert_eq!(
            parse_script("# avance inicial\nL R\n").unwrap(),
            [tick(TickInput::LEFT), tick(TickInput::RIGHT)]
        );
        // Trailing comment: tokens before `#` count, after do not.
        assert_eq!(
            parse_script("L R # avance inicial RJ\nJ\n").unwrap(),
            [
                tick(TickInput::LEFT),
                tick(TickInput::RIGHT),
                tick(TickInput::JUMP)
            ]
        );
        // `#` glued to a token cuts at the `#`.
        assert_eq!(
            parse_script("L#note\nR\n").unwrap(),
            [tick(TickInput::LEFT), tick(TickInput::RIGHT)]
        );
        assert_eq!(parse_script("# solo un comentario\n").unwrap(), []);
    }

    /* TASK-685: the single corpus shared with the JS comparator.
     * These tests are its provenance: they fail if the file
     * diverges from parse_token/parse_script or from
     * SimulationRulesVersion::expand_token. */
    const CORPUS: &str = include_str!("../play_script_corpus.json");

    fn corpus() -> serde_json::Value {
        serde_json::from_str(CORPUS).expect("corpus is valid JSON")
    }

    fn input_of(value: &serde_json::Value) -> TickInput {
        TickInput {
            left: value["left"].as_bool().expect("left bool"),
            right: value["right"].as_bool().expect("right bool"),
            jump: value["jump"].as_bool().expect("jump bool"),
        }
    }

    #[test]
    fn corpus_tokens_match_parse_token_including_aliases() {
        let corpus = corpus();
        for entry in corpus["tokens"].as_array().expect("tokens array") {
            let token = entry["token"].as_str().expect("token string");
            let action = parse_token(token).unwrap_or_else(|e| panic!("{token}: {e}"));
            // Case-insensitive spellings parse identically.
            assert_eq!(
                parse_token(&token.to_lowercase()).unwrap(),
                action,
                "lowercase `{token}`"
            );
            if entry["kind"] == "restart" {
                assert_eq!(action, ScriptAction::Restart, "token `{token}`");
            } else {
                assert_eq!(
                    action,
                    ScriptAction::Tick(input_of(&entry["input"])),
                    "token `{token}`"
                );
            }
        }
    }

    #[test]
    fn corpus_expansions_match_expand_token() {
        use gameplay_runtime::SimulationRulesVersion;

        let corpus = corpus();
        for entry in corpus["expansions"].as_array().expect("expansions array") {
            let version_id = entry["version"].as_str().expect("version string");
            let version = SimulationRulesVersion::parse(version_id)
                .unwrap_or_else(|e| panic!("{version_id}: {e}"));
            assert_eq!(version.id(), version_id);
            let steps_per_token = entry["steps_per_token"].as_u64().expect("steps count");
            assert_eq!(
                u64::from(version.steps_per_100ms()),
                steps_per_token,
                "steps_per_token for {version_id}"
            );
            let token = entry["token"].as_str().expect("token string");
            let base = match parse_token(token).unwrap() {
                ScriptAction::Tick(input) => input,
                ScriptAction::Restart => panic!("RESTART has no expansion vector (`{token}`)"),
            };
            let expected: Vec<TickInput> = entry["steps"]
                .as_array()
                .expect("steps array")
                .iter()
                .map(input_of)
                .collect();
            assert_eq!(
                version.expand_token(base),
                expected,
                "expansion of `{token}` under {version_id}"
            );
        }
    }

    #[test]
    fn corpus_scripts_match_parse_script() {
        let corpus = corpus();
        for entry in corpus["scripts"].as_array().expect("scripts array") {
            let name = entry["name"].as_str().expect("script name");
            let text = entry["text"].as_str().expect("script text");
            let expected: Vec<ScriptAction> = entry["expected"]
                .as_array()
                .expect("expected array")
                .iter()
                .map(|token| {
                    parse_token(token.as_str().expect("expected token")).expect("expected parses")
                })
                .collect();
            assert_eq!(
                parse_script(text).unwrap_or_else(|e| panic!("{name}: {e}")),
                expected,
                "script `{name}`"
            );
        }
    }

    #[test]
    fn corpus_negatives_unknown_token_and_unknown_version() {
        use gameplay_runtime::SimulationRulesVersion;

        let corpus = corpus();
        let unknown_token = &corpus["negatives"]["unknown_token"];
        let script = unknown_token["script"].as_str().expect("negative script");
        let token = unknown_token["token"].as_str().expect("negative token");
        assert_eq!(
            parse_script(script).unwrap_err(),
            format!("unknown script token `{token}`")
        );
        let version = corpus["negatives"]["unknown_version"]["version"]
            .as_str()
            .expect("negative version");
        let error = SimulationRulesVersion::parse(version).unwrap_err();
        assert!(
            error.contains(version) && error.contains("unknown simulation rules version"),
            "unknown version diagnostic must name the id, got: {error}"
        );
    }
}
