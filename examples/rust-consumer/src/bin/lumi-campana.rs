//! `lumi-campana` binary (TASK-624, RS-03 R22): thin CLI over
//! [`rust_consumer::campana::run_campaign`] — the Rust port of
//! `examples/lumi/campana/run-campana.mjs` (TASK-569). Chains
//! nivel-1..nivel-8 through the shipped `play-scene` runner,
//! persisting progreso.json after every level.
//!
//! All paths arrive by argument (consumer-installed rule):
//! `--play-scene`, `--scenes-dir`, `--scripts-dir`, `--out`.
//! `--force` replays already-completed levels.

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::campana::{CampaignRequest, run_campaign};

fn usage() -> ! {
    eprintln!(
        "usage: lumi-campana --play-scene <bin> --scenes-dir <dir> \\\n         --scripts-dir <dir> --out <progreso.json> [--force] [--campaign <label>]"
    );
    std::process::exit(2);
}

fn main() -> ExitCode {
    let mut request: Option<CampaignRequest> = None;
    let mut args = std::env::args().skip(1).peekable();
    fn slot<'a>(request: &'a mut Option<CampaignRequest>, flag: &str) -> &'a mut CampaignRequest {
        if request.is_none() {
            *request = Some(CampaignRequest {
                play_scene: PathBuf::new(),
                scenes_dir: PathBuf::new(),
                scripts_dir: PathBuf::new(),
                out: PathBuf::new(),
                force: false,
                campaign: "lumi".to_string(),
            });
        }
        let _ = flag;
        request.as_mut().expect("just initialized")
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--force" => slot(&mut request, &arg).force = true,
            "--play-scene" | "--scenes-dir" | "--scripts-dir" | "--out" | "--campaign" => {
                let value = args.next().unwrap_or_else(|| {
                    eprintln!("missing value for {arg}");
                    usage();
                });
                let req = slot(&mut request, &arg);
                match arg.as_str() {
                    "--play-scene" => req.play_scene = PathBuf::from(value),
                    "--scenes-dir" => req.scenes_dir = PathBuf::from(value),
                    "--scripts-dir" => req.scripts_dir = PathBuf::from(value),
                    "--out" => req.out = PathBuf::from(value),
                    "--campaign" => req.campaign = value,
                    _ => unreachable!(),
                }
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    let Some(request) = request else { usage() };
    if request.play_scene.as_os_str().is_empty()
        || request.scenes_dir.as_os_str().is_empty()
        || request.scripts_dir.as_os_str().is_empty()
        || request.out.as_os_str().is_empty()
    {
        usage();
    }
    match run_campaign(&request) {
        Ok(report) => {
            for outcome in &report.outcomes {
                println!("{}: {}", outcome.level_id, outcome.result_line);
            }
            for skipped in &report.skipped {
                println!("{skipped}: already completed, skipped");
            }
            println!("completed={}/8", report.completed_count);
            println!("OK campaña lumi completa 8/8");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("lumi-campana: {error}");
            ExitCode::FAILURE
        }
    }
}
