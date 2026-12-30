//! `package-verification` — thin CLI adapter over the TASK-792
//! package-verification domain (`gameplay_runtime::package_verification`).
//!
//! Subcommands (JSON on stdout, exit 0 on a well-formed call
//! regardless of the verdict inside; exit 2 on usage/IO/JSON
//! errors with the cause on stderr):
//!
//! - `evaluate --input <facts.json>` — facts are a JSON array of
//!   `{level_id, evidence:[{aspect,status,detail}]}` as collected
//!   by the adapter (scripts/validar-campana-792.mjs); prints the
//!   full `VerificationReport`.
//! - `save-checkpoint --dir <per-game-save-dir> --game-id <id>
//!   --campaign <id>` — loads the campaign save through
//!   `SaveStore` (checksum-validated) and prints
//!   `{checkpoint, source, diagnostic}`.
//! - `compare-checkpoints --expected <checkpoint.json>
//!   --actual <checkpoint.json>` — both files hold either a
//!   `Checkpoint` or a `SaveCheckpoint` JSON object (or `null`
//!   for missing evidence); prints the identity comparison.
//!   The two sides must be the same shape; mixing shapes is a
//!   usage error, never a pass.

use std::path::PathBuf;
use std::process::ExitCode;

use gameplay_runtime::package_verification::{
    Checkpoint, LevelVerificationInput, SaveCheckpoint, compare_checkpoint_identity,
    compare_save_checkpoint_identity, evaluate_report, load_save_checkpoint,
};

fn usage() -> ! {
    eprintln!(
        "usage:\n  package-verification evaluate --input <facts.json>\n  \
         package-verification save-checkpoint --dir <dir> --game-id <id> --campaign <id>\n  \
         package-verification compare-checkpoints --expected <json> --actual <json>"
    );
    std::process::exit(2);
}

fn arg(args: &[String], name: &str) -> String {
    match args.iter().position(|a| a == name) {
        Some(i) => match args.get(i + 1) {
            Some(value) => value.clone(),
            None => usage(),
        },
        None => usage(),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &str) -> T {
    let text = match std::fs::read_to_string(PathBuf::from(path)) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("package-verification: cannot read {path}: {error}");
            std::process::exit(2);
        }
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("package-verification: {path} is not valid JSON: {error}");
            std::process::exit(2);
        }
    }
}

fn print_json<T: serde::Serialize>(value: &T) {
    match serde_json::to_string_pretty(value) {
        Ok(text) => println!("{text}"),
        Err(error) => {
            eprintln!("package-verification: cannot serialize result: {error}");
            std::process::exit(2);
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else { usage() };
    match command.as_str() {
        "evaluate" => {
            let input: Vec<LevelVerificationInput> = read_json(&arg(&args, "--input"));
            print_json(&evaluate_report(input));
            ExitCode::SUCCESS
        }
        "save-checkpoint" => {
            let dir = arg(&args, "--dir");
            let game_id = arg(&args, "--game-id");
            let campaign = arg(&args, "--campaign");
            let (checkpoint, source, diagnostic) =
                load_save_checkpoint(std::path::Path::new(&dir), &game_id, &campaign);
            print_json(&serde_json::json!({
                "checkpoint": checkpoint,
                "source": source.as_str(),
                "diagnostic": diagnostic,
            }));
            ExitCode::SUCCESS
        }
        "compare-checkpoints" => {
            let expected_text =
                std::fs::read_to_string(arg(&args, "--expected")).unwrap_or_else(|e| {
                    eprintln!("package-verification: cannot read expected: {e}");
                    std::process::exit(2);
                });
            let actual_text = std::fs::read_to_string(arg(&args, "--actual")).unwrap_or_else(|e| {
                eprintln!("package-verification: cannot read actual: {e}");
                std::process::exit(2);
            });
            let expected_value: serde_json::Value = serde_json::from_str(&expected_text)
                .unwrap_or_else(|e| {
                    eprintln!("package-verification: expected is not JSON: {e}");
                    std::process::exit(2);
                });
            let actual_value: serde_json::Value = serde_json::from_str(&actual_text)
                .unwrap_or_else(|e| {
                    eprintln!("package-verification: actual is not JSON: {e}");
                    std::process::exit(2);
                });
            let is_checkpoint = |value: &serde_json::Value| {
                value
                    .as_object()
                    .is_some_and(|obj| obj.contains_key("load_snapshot_sha256"))
            };
            let both_null = expected_value.is_null() && actual_value.is_null();
            if !both_null && is_checkpoint(&expected_value) != is_checkpoint(&actual_value) {
                eprintln!(
                    "package-verification: checkpoint shapes differ (one side has \
                     load_snapshot_sha256, the other does not); refusing to compare"
                );
                return ExitCode::from(2);
            }
            if is_checkpoint(&expected_value) || is_checkpoint(&actual_value) {
                let expected: Option<Checkpoint> = serde_json::from_value(expected_value)
                    .unwrap_or_else(|e| {
                        eprintln!("package-verification: expected checkpoint invalid: {e}");
                        std::process::exit(2);
                    });
                let actual: Option<Checkpoint> = serde_json::from_value(actual_value)
                    .unwrap_or_else(|e| {
                        eprintln!("package-verification: actual checkpoint invalid: {e}");
                        std::process::exit(2);
                    });
                print_json(&compare_checkpoint_identity(
                    expected.as_ref(),
                    actual.as_ref(),
                ));
            } else {
                let expected: Option<SaveCheckpoint> = serde_json::from_value(expected_value)
                    .unwrap_or_else(|e| {
                        eprintln!("package-verification: expected save checkpoint invalid: {e}");
                        std::process::exit(2);
                    });
                let actual: Option<SaveCheckpoint> = serde_json::from_value(actual_value)
                    .unwrap_or_else(|e| {
                        eprintln!("package-verification: actual save checkpoint invalid: {e}");
                        std::process::exit(2);
                    });
                print_json(&compare_save_checkpoint_identity(
                    expected.as_ref(),
                    actual.as_ref(),
                ));
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
