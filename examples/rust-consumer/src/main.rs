//! `rust-consumer` binary (TASK-620): thin CLI over
//! [`rust_consumer::run_scenario`]. The editor is linked
//! in-process — this program spawns no editor CLI/server and needs
//! no Node and no rendering. All paths arrive by argument, so it
//! runs from any working directory.

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::{ScenarioRequest, run_scenario};

fn usage() -> ! {
    eprintln!(
        "usage: rust-consumer --project-dir <dir> [--scene-path <path>] \
         [--scene-id <id>] [--scene-name <name>]"
    );
    std::process::exit(2);
}

fn parse_args() -> ScenarioRequest {
    let mut project_dir: Option<PathBuf> = None;
    let mut scene_path: Option<String> = None;
    let mut scene_id: Option<String> = None;
    let mut scene_name: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| -> String {
            args.next().unwrap_or_else(|| {
                eprintln!("missing value for {flag}");
                usage();
            })
        };
        match arg.as_str() {
            "--project-dir" => project_dir = Some(PathBuf::from(value("--project-dir"))),
            "--scene-path" => scene_path = Some(value("--scene-path")),
            "--scene-id" => scene_id = Some(value("--scene-id")),
            "--scene-name" => scene_name = Some(value("--scene-name")),
            other if !other.starts_with('-') && project_dir.is_none() => {
                project_dir = Some(PathBuf::from(other));
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    let mut request = ScenarioRequest::new(project_dir.unwrap_or_else(|| usage()));
    if let Some(v) = scene_path {
        request.scene_path = v;
    }
    if let Some(v) = scene_id {
        request.scene_id = v;
    }
    if let Some(v) = scene_name {
        request.scene_name = v;
    }
    request
}

fn main() -> ExitCode {
    let request = parse_args();
    match run_scenario(&request) {
        Ok(report) => {
            println!("scene_path={}", report.scene_path);
            println!("scene_id={}", report.scene_id);
            println!("created_revision={}", report.created_revision);
            println!("final_revision={}", report.final_revision);
            println!("entity_count={}", report.entity_count);
            println!("entity_id={}", report.entity_id);
            println!("hero_translation_x={}", report.hero_translation_x);
            println!("stored_bytes={}", report.stored_bytes);
            println!(
                "stale_authoring_rejected={}",
                report.stale_authoring_rejected
            );
            println!("stale_save_rejected={}", report.stale_save_rejected);
            println!("undo_restored_bytes={}", report.undo_restored_bytes);
            println!("OK consumidor Rust externo: escena creada, editada, guardada y reabierta");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("rust-consumer: {error}");
            ExitCode::FAILURE
        }
    }
}
