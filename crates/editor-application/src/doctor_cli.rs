//! `doctor_cli` — batch Asset/Motion Doctor over JSON files
//! (TASK-230, composable-studio C24).
//!
//! Native-only batch surface over the [`crate::doctor`] service:
//! reads a scene document JSON file (same bytes the project store
//! keeps), optionally a C02 `RecipeRegistry` JSON, C22
//! `CandidateRecord` list JSON and a standalone C14 `AtlasPlan`
//! JSON, and prints the typed report as one JSON object.
//!
//! - `check --document F [--registry F] [--candidates F] [--atlas-plan F]`
//!   `[--category a,b] [--class measured|judgment]
//!   [--severity error|advisory] [--kind K] [--id ID]
//!   [--method M] [--text S]` (TASK-242 selective query): exit 0
//!   when no Measured defect exists in the filtered report, 1
//!   when at least one does (Judgment advisories never change
//!   the exit code; with no filters the filtered report is the
//!   full report).
//! - `correct --document F --out F [--authorize kind,...] ...`:
//!   with `--authorize`, applies only the named mechanical
//!   corrections and writes the corrected document to `--out`;
//!   without it, `--out` receives the document unchanged and the
//!   outcome lists the proposed kinds. Nothing is ever mutated
//!   silently.
//! - `impact --document F --kind K --id ID [...]`: dependent
//!   artifacts of the named artifact, sorted.
//!
//! Usage/store failures exit 2 with `{ok:false,error}` on stderr.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use editor_model::atlas::AtlasPlan;
use editor_model::document::SceneDocument;
use editor_model::error_code::ErrorCode;
use editor_model::recipes::RecipeRegistry;
use serde_json::{Value, json};

use crate::doctor::{
    ArtifactKind, ArtifactRef, CorrectionAuthorization, DoctorCategory, DoctorConfig, DoctorMethod,
    DoctorQuery, DoctorSnapshot, FindingClass, FindingSeverity, apply_corrections, diagnose,
    impact_of,
};
use crate::extension::asset_factory::CandidateRecord;

/// Outcome of one `doctor_cli::execute` call (scene_cli pattern).
pub struct DoctorExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

fn err(code: i32, message: String) -> DoctorExecResult {
    DoctorExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "error": {"code": ErrorCode::DoctorError, "message": message}})
        ),
    }
}

fn ok(value: Value, code: i32) -> DoctorExecResult {
    DoctorExecResult {
        exit_code: code,
        stdout: format!(
            "{}\n",
            serde_json::to_string(&value).expect("doctor payload always serializes")
        ),
        stderr: String::new(),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Result<T, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {what} {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "{what} {} is not valid JSON for its schema: {e}",
            path.display()
        )
    })
}

fn load_snapshot(opts: &HashMap<String, String>) -> Result<DoctorSnapshot, String> {
    let document_path = opts
        .get("document")
        .ok_or_else(|| "missing required --document <scene.json>".to_string())?;
    let document: SceneDocument = read_json(Path::new(document_path), "scene document")?;
    let recipes = match opts.get("registry") {
        Some(path) => Some(read_json::<RecipeRegistry>(
            Path::new(path),
            "recipe registry",
        )?),
        None => None,
    };
    let candidates = match opts.get("candidates") {
        Some(path) => read_json::<Vec<CandidateRecord>>(Path::new(path), "candidates")?,
        None => Vec::new(),
    };
    let atlas_plan = match opts.get("atlas-plan") {
        Some(path) => Some(read_json::<AtlasPlan>(Path::new(path), "atlas plan")?),
        None => None,
    };
    Ok(DoctorSnapshot {
        document: Some(document),
        recipes,
        candidates,
        atlas_plan,
        texture_sets: Vec::new(),
    })
}

/// Execute one `editor-doctor-cli` invocation in-process. `args`
/// excludes the program name.
pub fn execute(args: Vec<String>) -> DoctorExecResult {
    let (command, opts) = match crate::cli_flags::parse_command_opts(
        &args,
        "usage: editor-doctor-cli <check|correct|impact> --document <scene.json> [...]",
    ) {
        Ok(parsed) => parsed,
        Err(message) => return err(2, message),
    };
    match command.as_str() {
        "check" => run_check(&opts),
        "correct" => run_correct(&opts),
        "impact" => run_impact(&opts),
        other => err(
            2,
            format!("unknown doctor subcommand '{other}' (valid: check, correct, impact)"),
        ),
    }
}

/// Parse the TASK-242 selective-query flags of `check`.
/// Unknown tokens are usage errors (exit 2), never silently
/// dropped filters.
fn parse_query(opts: &HashMap<String, String>) -> Result<DoctorQuery, String> {
    let mut query = DoctorQuery::default();
    if let Some(list) = opts.get("category") {
        let mut categories = std::collections::BTreeSet::new();
        for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            categories.insert(DoctorCategory::from_name(part).map_err(|e| e.to_string())?);
        }
        query.categories = Some(categories);
    }
    if let Some(class) = opts.get("class") {
        query.class = Some(match class.as_str() {
            "measured" => FindingClass::Measured,
            "judgment" => FindingClass::Judgment,
            other => {
                return Err(format!(
                    "unknown --class '{other}' (valid: measured, judgment)"
                ));
            }
        });
    }
    if let Some(severity) = opts.get("severity") {
        query.severity = Some(match severity.as_str() {
            "error" => FindingSeverity::Error,
            "advisory" => FindingSeverity::Advisory,
            other => {
                return Err(format!(
                    "unknown --severity '{other}' (valid: error, advisory)"
                ));
            }
        });
    }
    if let Some(method) = opts.get("method") {
        query.method = Some(DoctorMethod::from_name(method).map_err(|e| e.to_string())?);
    }
    if let Some(text) = opts.get("text") {
        query.text = Some(text.clone());
    }
    // --kind/--id address the primary artifact exactly; a lone
    // --id without --kind cannot form a typed ref, so it is an
    // explicit usage error rather than a fuzzy match.
    match (opts.get("kind"), opts.get("id")) {
        (Some(kind), Some(id)) => {
            let kind = ArtifactKind::from_name(kind).map_err(|e| e.to_string())?;
            query.artifact = Some(ArtifactRef::new(kind, id.clone()));
        }
        (Some(kind), None) => {
            query.artifact_kind = Some(ArtifactKind::from_name(kind).map_err(|e| e.to_string())?);
        }
        (None, Some(_)) => {
            return Err("--id requires --kind <artifact-kind> (typed artifact ref)".to_string());
        }
        (None, None) => {}
    }
    Ok(query)
}

fn run_check(opts: &HashMap<String, String>) -> DoctorExecResult {
    let snapshot = match load_snapshot(opts) {
        Ok(s) => s,
        Err(message) => return err(2, message),
    };
    let query = match parse_query(opts) {
        Ok(q) => q,
        Err(message) => return err(2, message),
    };
    match diagnose(&snapshot, &DoctorConfig::default()) {
        Ok(full_report) => {
            let report = full_report.query(&query);
            let code = if report.is_clean_measured() { 0 } else { 1 };
            // TASK-787: the agentic identity of each finding in the
            // filtered report (measured section then judgment
            // section, the order the report itself lists), stamped
            // with the diagnosed document's revision — the same
            // derivation and token the editor view presents.
            let revision = snapshot
                .document
                .as_ref()
                .map(crate::doctor::document_revision)
                .unwrap_or_default();
            let diagnostics: Vec<_> = report
                .measured
                .iter()
                .chain(report.judgment.iter())
                .map(|f| f.diagnostic_identity(&revision))
                .collect();
            ok(
                json!({
                    "ok": true,
                    "command": "check",
                    "filtered": !query.is_empty(),
                    "revision": revision,
                    "measured_count": report.measured_count(),
                    "judgment_count": report.judgment_count(),
                    "report": serde_json::to_value(&report).expect("report serializes"),
                    "diagnostics": serde_json::to_value(&diagnostics).expect("diagnostics serialize"),
                }),
                code,
            )
        }
        Err(error) => err(2, error.to_string()),
    }
}

fn run_correct(opts: &HashMap<String, String>) -> DoctorExecResult {
    let snapshot = match load_snapshot(opts) {
        Ok(s) => s,
        Err(message) => return err(2, message),
    };
    let out_path = match opts.get("out") {
        Some(path) => PathBuf::from(path),
        None => return err(2, "missing required --out <corrected.json>".to_string()),
    };
    let config = DoctorConfig::default();
    let report = match diagnose(&snapshot, &config) {
        Ok(r) => r,
        Err(error) => return err(2, error.to_string()),
    };
    let authorization = match opts.get("authorize") {
        Some(list) => match CorrectionAuthorization::parse(list) {
            Ok(auth) => Some(auth),
            Err(error) => return err(2, error.to_string()),
        },
        None => None,
    };
    let mut doc = snapshot.document.clone().expect("snapshot has document");
    match apply_corrections(&mut doc, &report, authorization.as_ref(), &config) {
        Ok(outcome) => {
            let text = match serde_json::to_string_pretty(&doc) {
                Ok(text) => text,
                Err(error) => {
                    return err(2, format!("cannot serialize corrected document: {error}"));
                }
            };
            if let Err(error) = std::fs::write(&out_path, text) {
                return err(2, format!("cannot write {}: {error}", out_path.display()));
            }
            ok(
                json!({
                    "ok": true,
                    "command": "correct",
                    "authorized": outcome.authorized,
                    "applied": outcome.applied.len(),
                    "skipped": outcome.skipped.len(),
                    "proposed": outcome.proposed.iter().map(|k| k.as_str()).collect::<Vec<_>>(),
                    "affected_tests": outcome.affected_tests,
                    "executed_checks": outcome.executed_checks,
                    "revalidation_measured_count": outcome.revalidation.as_ref().map(|r| r.measured_count()),
                    "out": out_path.to_string_lossy(),
                }),
                0,
            )
        }
        Err(error) => err(2, error.to_string()),
    }
}

fn run_impact(opts: &HashMap<String, String>) -> DoctorExecResult {
    let snapshot = match load_snapshot(opts) {
        Ok(s) => s,
        Err(message) => return err(2, message),
    };
    let kind_name = match opts.get("kind") {
        Some(kind) => kind.clone(),
        None => return err(2, "missing required --kind <artifact-kind>".to_string()),
    };
    let id = match opts.get("id") {
        Some(id) => id.clone(),
        None => return err(2, "missing required --id <artifact-id>".to_string()),
    };
    let kind = match crate::doctor::ArtifactKind::from_name(&kind_name) {
        Ok(kind) => kind,
        Err(error) => return err(2, error.to_string()),
    };
    let artifact = ArtifactRef::new(kind, id);
    let impact = impact_of(&snapshot, &artifact);
    ok(
        json!({
            "ok": true,
            "command": "impact",
            "artifact": impact.artifact.describe(),
            "dependents": impact.dependents.iter().map(|d| d.describe()).collect::<Vec<_>>(),
        }),
        0,
    )
}
