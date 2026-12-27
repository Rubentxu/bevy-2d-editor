//! `lumi-despertar` binary (TASK-624, RS-03 R22): thin CLI over
//! [`rust_consumer::lumi::run_lumi`]. Generates "El despertar"
//! in-process (no Node, no editor-sdk-server, no npm) and prints
//! the report as `key=value` lines.
//!
//! Atlas source: `--atlas <png>` imports that file; by default
//! the procedural Rust atlas (seed `--seed`, default 4201) is
//! generated and imported. The scene document is identical
//! either way (it only references `lumi.png` by id).

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::arte::atlas_png;
use rust_consumer::lumi::{LumiRequest, run_lumi};

fn usage() -> ! {
    eprintln!("usage: lumi-despertar --project-dir <dir> [--atlas <png>] [--seed <u32>]");
    std::process::exit(2);
}

fn main() -> ExitCode {
    let mut project_dir: Option<PathBuf> = None;
    let mut atlas_path: Option<PathBuf> = None;
    let mut seed: u32 = rust_consumer::arte::CANONICAL_SEED;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-dir" => {
                project_dir = Some(PathBuf::from(args.next().unwrap_or_else(|| usage())));
            }
            "--atlas" => {
                atlas_path = Some(PathBuf::from(args.next().unwrap_or_else(|| usage())));
            }
            "--seed" => {
                let value = args.next().unwrap_or_else(|| usage());
                seed = value.parse().unwrap_or_else(|_| {
                    eprintln!("invalid --seed {value}");
                    usage();
                });
            }
            other if !other.starts_with('-') && project_dir.is_none() => {
                project_dir = Some(PathBuf::from(other));
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    let Some(project_dir) = project_dir else {
        usage()
    };
    let atlas_png = match &atlas_path {
        Some(path) => match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("lumi-despertar: read atlas {}: {e}", path.display());
                return ExitCode::FAILURE;
            }
        },
        None => match atlas_png(seed) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("lumi-despertar: generate atlas seed {seed}: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    match run_lumi(&LumiRequest::new(project_dir, atlas_png)) {
        Ok(report) => {
            println!("scene_path={}", report.scene_path);
            println!("scene_id={}", report.scene_id);
            println!("scene_sha256={}", report.scene_sha256);
            println!("atlas_sha256={}", report.atlas_sha256);
            println!("atlas_bytes={}", report.atlas_bytes);
            println!("entity_count={}", report.entity_count);
            println!("clip_count={}", report.clip_count);
            println!("reopen_identical={}", report.reopen_identical);
            println!("sidecar_consistent={}", report.sidecar_consistent);
            println!("wrong_type_rejected={}", report.wrong_type_rejected);
            println!("stale_rejected={}", report.stale_rejected);
            println!("duplicate_rejected={}", report.duplicate_rejected);
            println!("undo_restored_bytes={}", report.undo_restored_bytes);
            println!("lumi_jump_force={}", report.lumi_jump_force);
            println!("lumi_speed={}", report.lumi_speed);
            println!("OK LUMI generado y reabierto sin npm");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("lumi-despertar: {error}");
            ExitCode::FAILURE
        }
    }
}
