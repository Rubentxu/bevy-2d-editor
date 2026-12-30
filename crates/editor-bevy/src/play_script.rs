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
//!
//! Consumers (TASK-713): `play-window`'s `cli` seam resolves
//! `--script`/`--inputs` into text and feeds it to
//! [`parse_script`] here; its window keyboard adapter maps
//! physical keys onto [`TickInput`] presentation-side. Neither
//! re-implements this grammar — the extractor and the advance
//! below stay the only homes.
//!
//! Script advance (TASK-684): [`advance_action`] is the single
//! home of "expand one action, feed its steps, stop at the
//! first terminal step inside the token" that `play-scene` and
//! `play-window` (headless and campaign runs) used to repeat.
//! Tokens ([`ScriptToken`], 100 ms currency) and physical steps
//! ([`PhysicalStep`], the rules version's cadence) are distinct
//! types; expansion itself stays with
//! [`SimulationRulesVersion::expand_token`] in `gameplay-runtime`.
//!
//! Script observation (TASK-741): the trace and headless RESULT
//! line shapes ([`RESTART_TRACE_LINE`], [`format_trace_line`],
//! [`format_headless_result_line`]) are the single home of the
//! per-token observation both binaries print after
//! [`advance_action`]; the three former loops (play-scene, the
//! play-window headless twin and its campaign headless chain)
//! were contrasted and are equivalent in this observation —
//! they keep their own loop and surrounding lines (campaign
//! `CAMPAIGN …` continuations, exit-code mapping) and only
//! share these formatters. The windowed close line is a
//! different legitimate format (campaign level/progress
//! suffixes, outcome tick) and stays with `play-window`.

use gameplay_runtime::{SimulationRulesVersion, TickInput};

/// One 100 ms script-token input: the currency scripts are
/// counted in (TASK-633). A token is handed to [`expand_token`]
/// and becomes one physical step at 10 Hz or six at 60 Hz
/// ([`PhysicalStep`]); it is never fed to the simulation
/// directly, so token and step are distinct types (TASK-684).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptToken(TickInput);

impl ScriptToken {
    /// Wrap a raw input as a script token.
    pub const fn new(input: TickInput) -> Self {
        Self(input)
    }

    /// The token's held directions and jump press.
    pub const fn input(self) -> TickInput {
        self.0
    }
}

impl From<TickInput> for ScriptToken {
    fn from(input: TickInput) -> Self {
        Self(input)
    }
}

/// One physical simulation step at a rules version's cadence
/// (0.1 s at 10 Hz, 1/60 s at 60 Hz). Steps are minted only by
/// [`expand_token`]: the first step of a token carries its full
/// input (the single jump edge), later steps carry the held
/// directions with jump released — a hand-built step could
/// smuggle in a second edge, so there is no public constructor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalStep(TickInput);

impl PhysicalStep {
    /// The input to apply on this step.
    pub const fn input(self) -> TickInput {
        self.0
    }
}

/// One scripted action: a tick token (see [`ScriptToken`]), or
/// a match restart (`HeadlessRunner::restart` /
/// `restore_match_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptAction {
    Tick(ScriptToken),
    Restart,
}

/// Translate one script token (case-insensitive) to its action:
///
/// - `L` / `LEFT` — left; `R` / `RIGHT` — right; `J` / `JUMP` — jump
/// - `RJ` — right+jump; `LJ` — left+jump
/// - `.` / `-` / `NONE` — no input
/// - `RESTART` — restore the initial match state
pub fn parse_token(token: &str) -> Result<ScriptAction, String> {
    let tick = ScriptAction::Tick;
    match token.to_ascii_uppercase().as_str() {
        "L" | "LEFT" => Ok(tick(ScriptToken::new(TickInput::LEFT))),
        "R" | "RIGHT" => Ok(tick(ScriptToken::new(TickInput::RIGHT))),
        "J" | "JUMP" => Ok(tick(ScriptToken::new(TickInput::JUMP))),
        "RJ" => Ok(tick(ScriptToken::new(TickInput {
            left: false,
            right: true,
            jump: true,
        }))),
        "LJ" => Ok(tick(ScriptToken::new(TickInput {
            left: true,
            right: false,
            jump: true,
        }))),
        "." | "-" | "NONE" => Ok(tick(ScriptToken::new(TickInput::NONE))),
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

/// Expand one 100 ms [`ScriptToken`] into the physical steps
/// of `version`, delegating the cadence and the
/// single-jump-edge rule to
/// [`SimulationRulesVersion::expand_token`].
pub fn expand_token(version: SimulationRulesVersion, token: ScriptToken) -> Vec<PhysicalStep> {
    version
        .expand_token(token.input())
        .into_iter()
        .map(PhysicalStep)
        .collect()
}

/// The simulation surface the script advance needs (TASK-684):
/// apply one physical step, restart the match, and report
/// whether the outcome is terminal. `HeadlessRunner`
/// implements it in native builds (below); the tests drive a
/// fake runner through the same code path.
pub trait ScriptStepRunner {
    /// Advance the simulation by one physical step.
    fn apply_physical_step(&mut self, step: PhysicalStep);
    /// Restore the initial match state.
    fn restart_match(&mut self);
    /// Whether the match outcome is terminal.
    fn outcome_is_terminal(&self) -> bool;
}

/// What [`advance_action`] did with one scripted action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionAdvance {
    /// A `RESTART` action: the match was restored and the
    /// token counter reset to zero.
    Restarted,
    /// A tick token arrived after a terminal outcome: it was
    /// skipped — not counted, no steps fed — so a later
    /// `RESTART` can still be honoured.
    SkippedAfterTerminal,
    /// A tick token was counted and expanded; `steps_run`
    /// physical steps were fed, stopping at the first terminal
    /// step inside the token.
    Advanced { steps_run: u32 },
}

/// Advance the simulation by one scripted action (TASK-684):
/// the single home of the loop both play binaries used to
/// repeat. `tokens_run` counts tokens (100 ms currency), is
/// reset by `RESTART`, and is left untouched by a skipped
/// token. Trace and RESULT printing stay with the caller,
/// which reads the returned [`ActionAdvance`].
pub fn advance_action<R: ScriptStepRunner>(
    runner: &mut R,
    version: SimulationRulesVersion,
    action: ScriptAction,
    tokens_run: &mut u64,
) -> ActionAdvance {
    match action {
        ScriptAction::Restart => {
            runner.restart_match();
            *tokens_run = 0;
            ActionAdvance::Restarted
        }
        ScriptAction::Tick(token) => {
            // Once the match is terminal, tick tokens are
            // skipped (the outcome no longer changes) but the
            // scan continues so a later RESTART is honoured
            // and the second match plays out.
            if runner.outcome_is_terminal() {
                return ActionAdvance::SkippedAfterTerminal;
            }
            *tokens_run += 1;
            let mut steps_run = 0;
            for step in expand_token(version, token) {
                runner.apply_physical_step(step);
                steps_run += 1;
                if runner.outcome_is_terminal() {
                    break;
                }
            }
            ActionAdvance::Advanced { steps_run }
        }
    }
}

/// Trace line printed for a `RESTART` advance (TASK-741): the
/// match was restored, so the observation is the fresh state
/// (score 0, still playing) — byte-identical across
/// `play-scene` and both `play-window` headless loops.
pub const RESTART_TRACE_LINE: &str = "restart score=0 outcome=playing";

/// One per-token trace observation (TASK-741): `player` is the
/// already-projected player text
/// ([`crate::actor_reading::format_player_position`]), `outcome`
/// the match outcome's `as_str()`. Byte-identical to the lines
/// both binaries printed before the extraction.
pub fn format_trace_line(
    tokens_run: u64,
    player: &str,
    score: u32,
    total_pickups: u32,
    outcome: &str,
) -> String {
    format!("tick={tokens_run} player={player} score={score}/{total_pickups} outcome={outcome}")
}

/// Parse `--trace` output (TASK-789) into export-leg tape
/// frames for [`gameplay_runtime::first_divergence::compare_runs`].
///
/// The trace is the only per-tick surface the distributed
/// player binary (`play-window --headless --trace`, the export
/// template) publishes, so a frame carries exactly what a trace
/// line states — `tick` (1-based token count, mapped to the
/// 0-based tape index), the projected player position (actor
/// `Player`; `none` = no player projected that tick), score /
/// total pickups and outcome — and `None` for everything the
/// trace does not emit (velocity, gravity, grounded, camera,
/// animation, inventory, events). Those fields then compare
/// as NOT_RUN for the exported leg, never as equal.
///
/// A `restart …` line restarts the attempt: frames collected
/// before it are dropped (the comparison is per attempt; a
/// multi-attempt tape must be compared per segment). Other
/// lines (identity banner, `RESULT …`) are ignored. A malformed
/// `tick=` line fails typed with the offending line.
pub fn parse_trace_frames(
    text: &str,
) -> Result<Vec<gameplay_runtime::first_divergence::TickFrame>, String> {
    use std::collections::BTreeMap;

    use gameplay_runtime::first_divergence::{ActorFrame, TickFrame};

    let mut frames: Vec<TickFrame> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("restart ") {
            frames.clear();
            continue;
        }
        if !line.starts_with("tick=") {
            continue;
        }
        let malformed = || format!("malformed trace line `{line}`");
        let mut tick: Option<u64> = None;
        let mut player: Option<Option<[f32; 2]>> = None;
        let mut score: Option<u32> = None;
        let mut total_pickups: Option<u32> = None;
        let mut outcome: Option<String> = None;
        for field in line.split_whitespace() {
            if let Some(v) = field.strip_prefix("tick=") {
                tick = Some(v.parse().map_err(|_| malformed())?);
            } else if let Some(v) = field.strip_prefix("player=") {
                let parsed = if v == "none" {
                    None
                } else {
                    let inner = v
                        .strip_prefix('(')
                        .and_then(|s| s.strip_suffix(')'))
                        .ok_or_else(malformed)?;
                    let (x, y) = inner.split_once(',').ok_or_else(malformed)?;
                    Some([
                        x.trim().parse().map_err(|_| malformed())?,
                        y.trim().parse().map_err(|_| malformed())?,
                    ])
                };
                player = Some(parsed);
            } else if let Some(v) = field.strip_prefix("score=") {
                let mut halves = v.split('/');
                score = Some(
                    halves
                        .next()
                        .ok_or_else(malformed)?
                        .parse()
                        .map_err(|_| malformed())?,
                );
                total_pickups = Some(
                    halves
                        .next()
                        .ok_or_else(malformed)?
                        .parse()
                        .map_err(|_| malformed())?,
                );
            } else if let Some(v) = field.strip_prefix("outcome=") {
                outcome = Some(v.to_string());
            }
        }
        let (tick, player, score, total_pickups, outcome) =
            match (tick, player, score, total_pickups, outcome) {
                (Some(t), Some(p), Some(s), Some(tp), Some(o)) => (t, p, s, tp, o),
                _ => return Err(malformed()),
            };
        if tick == 0 {
            return Err(malformed());
        }
        let mut actors: BTreeMap<String, ActorFrame> = BTreeMap::new();
        if let Some([x, y]) = player {
            actors.insert(
                "Player".to_string(),
                ActorFrame {
                    translation: [x, y, 0.0],
                    velocity: None,
                    grounded: None,
                    gravity: None,
                    enemy_direction: None,
                    animation: None,
                },
            );
        }
        frames.push(TickFrame {
            tick: tick - 1,
            actors,
            camera: None,
            score,
            total_pickups,
            outcome,
            inventory: None,
            events: None,
        });
    }
    Ok(frames)
}

/// The headless close line (TASK-741), shared by `play-scene`,
/// the `play-window` headless twin and each level of the
/// campaign headless chain: `player` is the already-projected
/// player text, `scene` the scene path display. (The windowed
/// close line differs legitimately — campaign suffixes and the
/// outcome tick — and is not this formatter.)
pub fn format_headless_result_line(
    outcome: &str,
    score: u32,
    total_pickups: u32,
    ticks: u64,
    player: &str,
    scene: &str,
) -> String {
    format!(
        "RESULT outcome={outcome} score={score}/{total_pickups} ticks={ticks} player={player} scene={scene}"
    )
}

// The `examples-bevy-harness` dependency is native-only (the
// WASM library never drives scripts), mirroring Cargo's target
// split; both play binaries run natively against this impl.
#[cfg(not(target_arch = "wasm32"))]
impl ScriptStepRunner for examples_bevy_harness::HeadlessRunner {
    fn apply_physical_step(&mut self, step: PhysicalStep) {
        self.tick(step.input());
    }

    fn restart_match(&mut self) {
        self.restart();
    }

    fn outcome_is_terminal(&self) -> bool {
        self.match_state().outcome.is_terminal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_tokens_and_historical_aliases() {
        let tick = |input: TickInput| ScriptAction::Tick(ScriptToken::new(input));
        let cases = [
            ("L", tick(TickInput::LEFT)),
            ("LEFT", tick(TickInput::LEFT)),
            ("left", tick(TickInput::LEFT)),
            ("R", tick(TickInput::RIGHT)),
            ("RIGHT", tick(TickInput::RIGHT)),
            ("right", tick(TickInput::RIGHT)),
            ("J", tick(TickInput::JUMP)),
            ("JUMP", tick(TickInput::JUMP)),
            ("jump", tick(TickInput::JUMP)),
            (
                "RJ",
                tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
            ),
            (
                "rj",
                tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
            ),
            (
                "LJ",
                tick(TickInput {
                    left: true,
                    right: false,
                    jump: true,
                }),
            ),
            (".", tick(TickInput::NONE)),
            ("-", tick(TickInput::NONE)),
            ("NONE", tick(TickInput::NONE)),
            ("none", tick(TickInput::NONE)),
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
        let tick = |input: TickInput| ScriptAction::Tick(ScriptToken::new(input));
        assert_eq!(
            parse_script("L,R RJ\nLJ . - NONE RESTART #heading\n").unwrap(),
            [
                tick(TickInput::LEFT),
                tick(TickInput::RIGHT),
                tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
                tick(TickInput {
                    left: true,
                    right: false,
                    jump: true,
                }),
                tick(TickInput::NONE),
                tick(TickInput::NONE),
                tick(TickInput::NONE),
                ScriptAction::Restart,
            ]
        );
        assert_eq!(
            parse_script("L BOGUS").unwrap_err(),
            "unknown script token `BOGUS`"
        );
    }

    #[test]
    fn trace_frames_parse_exported_lines_and_restart_segments() {
        // TASK-789: identity/RESULT lines are ignored, tick is
        // 1-based in the trace and 0-based on the tape, and a
        // restart drops the previous attempt's frames.
        let text = "\
play-window project=\"x\" profile=legacy
tick=1 player=(0,26) score=0/3 outcome=playing
tick=2 player=(20.5,-4) score=1/3 outcome=playing
restart score=0 outcome=playing
tick=1 player=none score=0/3 outcome=playing
RESULT outcome=playing score=0/3 ticks=1 player=none scene=x
";
        let frames = parse_trace_frames(text).expect("trace parses");
        assert_eq!(frames.len(), 1, "restart keeps only the new attempt");
        let frame = &frames[0];
        assert_eq!(frame.tick, 0);
        assert!(frame.actors.is_empty(), "player=none projects no actor");
        assert_eq!((frame.score, frame.total_pickups), (0, 3));
        assert_eq!(frame.outcome, "playing");
        // Everything the trace does not emit stays unobserved.
        assert_eq!(frame.camera, None);
        assert_eq!(frame.events, None);
        assert_eq!(frame.inventory, None);

        let frames = parse_trace_frames(
            "tick=1 player=(0,26) score=0/3 outcome=playing\n\
             tick=2 player=(20.5,-4) score=1/3 outcome=playing\n",
        )
        .expect("trace parses");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].tick, 1);
        let player = &frames[1].actors["Player"];
        assert_eq!(player.translation, [20.5, -4.0, 0.0]);
        assert_eq!(player.velocity, None);
        assert_eq!(player.gravity, None);
        assert_eq!(player.grounded, None);

        assert!(
            parse_trace_frames("tick=x player=(0,0) score=0/0 outcome=playing\n").is_err(),
            "malformed tick lines fail typed"
        );
        assert!(
            parse_trace_frames("tick=1 player=(0) score=0/0 outcome=playing\n").is_err(),
            "malformed player projection fails typed"
        );
    }

    #[test]
    fn comment_runs_to_end_of_line() {
        let tick = |input: TickInput| ScriptAction::Tick(ScriptToken::new(input));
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
                    ScriptAction::Tick(ScriptToken::new(input_of(&entry["input"]))),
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
                ScriptAction::Tick(token) => token.input(),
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

    /* TASK-684: the extracted advance. A fake runner latches
     * terminal after a chosen number of physical steps, so the
     * stop-inside-token, skip-after-terminal and
     * restart-resets-count rules are pinned without a scene. */
    struct FakeRunner {
        steps: Vec<PhysicalStep>,
        restarts: u32,
        terminal: bool,
        steps_until_terminal: Option<u32>,
    }

    impl FakeRunner {
        fn new() -> Self {
            Self {
                steps: Vec::new(),
                restarts: 0,
                terminal: false,
                steps_until_terminal: None,
            }
        }
    }

    impl ScriptStepRunner for FakeRunner {
        fn apply_physical_step(&mut self, step: PhysicalStep) {
            self.steps.push(step);
            if let Some(left) = self.steps_until_terminal.as_mut()
                && *left > 0
            {
                *left -= 1;
                if *left == 0 {
                    self.terminal = true;
                }
            }
        }

        fn restart_match(&mut self) {
            self.restarts += 1;
            self.steps.clear();
            self.terminal = false;
        }

        fn outcome_is_terminal(&self) -> bool {
            self.terminal
        }
    }

    #[test]
    fn expand_token_mints_physical_steps_with_a_single_jump_edge() {
        let rj = ScriptToken::new(TickInput {
            left: false,
            right: true,
            jump: true,
        });
        let steps = expand_token(SimulationRulesVersion::Current60Hz, rj);
        assert_eq!(steps.len(), 6);
        assert_eq!(steps[0].input(), rj.input());
        for step in &steps[1..] {
            assert_eq!(
                step.input(),
                TickInput {
                    left: false,
                    right: true,
                    jump: false,
                }
            );
        }
        // 10 Hz: the token is its single physical step.
        let steps = expand_token(SimulationRulesVersion::Historical10Hz, rj);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].input(), rj.input());
    }

    #[test]
    fn sixty_hz_token_stops_at_the_terminal_step_inside_it() {
        let mut runner = FakeRunner::new();
        runner.steps_until_terminal = Some(3);
        let mut tokens_run = 0;
        let advance = advance_action(
            &mut runner,
            SimulationRulesVersion::Current60Hz,
            ScriptAction::Tick(ScriptToken::new(TickInput {
                left: false,
                right: true,
                jump: true,
            })),
            &mut tokens_run,
        );
        assert_eq!(advance, ActionAdvance::Advanced { steps_run: 3 });
        assert_eq!(tokens_run, 1);
        assert_eq!(runner.steps.len(), 3);
        assert!(runner.steps[0].input().jump);
        assert!(!runner.steps[1].input().jump);
        assert!(runner.terminal);
    }

    #[test]
    fn tick_after_terminal_is_skipped_without_counting() {
        let mut runner = FakeRunner::new();
        runner.terminal = true;
        let mut tokens_run = 7;
        let advance = advance_action(
            &mut runner,
            SimulationRulesVersion::Historical10Hz,
            ScriptAction::Tick(ScriptToken::new(TickInput::RIGHT)),
            &mut tokens_run,
        );
        assert_eq!(advance, ActionAdvance::SkippedAfterTerminal);
        assert_eq!(tokens_run, 7);
        assert!(runner.steps.is_empty());
    }

    #[test]
    fn restart_resets_the_token_count_and_clears_terminal() {
        let mut runner = FakeRunner::new();
        runner.terminal = true;
        let mut tokens_run = 5;
        let advance = advance_action(
            &mut runner,
            SimulationRulesVersion::Historical10Hz,
            ScriptAction::Restart,
            &mut tokens_run,
        );
        assert_eq!(advance, ActionAdvance::Restarted);
        assert_eq!(tokens_run, 0);
        assert_eq!(runner.restarts, 1);
        assert!(!runner.terminal);
    }

    /* TASK-741: the shared trace/RESULT observation shapes are
     * byte-identical to what play-scene and play-window printed
     * before the extraction (golden-pinned by the binary runs). */
    #[test]
    fn shared_observation_lines_keep_the_historical_shapes() {
        assert_eq!(RESTART_TRACE_LINE, "restart score=0 outcome=playing");
        assert_eq!(
            format_trace_line(3, "(-60.000008,0)", 1, 3, "playing"),
            "tick=3 player=(-60.000008,0) score=1/3 outcome=playing"
        );
        assert_eq!(
            format_headless_result_line("win", 3, 3, 21, "(300,40)", "scenes/level1.scene.json"),
            "RESULT outcome=win score=3/3 ticks=21 player=(300,40) scene=scenes/level1.scene.json"
        );
    }
}
