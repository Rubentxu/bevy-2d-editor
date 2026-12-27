//! `kit-platformer` binary (TASK-621, KIT-01 R22): thin CLI over
//! [`rust_consumer::kit::run_kit_platformer`]. Creates the playable
//! platformer kit scene in-process (no editor binary, no Node, no
//! rendering) and prints the named jump-control surface plus the
//! measured apex for the shared default (650 u/s) and the declared
//! `jump_velocity`, so changing the parameter shows its effect.
//!
//! Play the created scene headlessly afterwards with the shipped
//! runner: `play-scene --scene <scene.json> --inputs "J,.,…" --trace`
//! (see README.md).

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::kit::{KitPlatformerRequest, measure_jump, run_kit_platformer};

fn usage() -> ! {
    eprintln!(
        "usage: kit-platformer --project-dir <dir> [--scene-path <path>] \
         [--scene-id <id>] [--seed <u64>] [--jump-velocity <u/s>] \
         [--gravity <u/s²>] [--max-fall-speed <u/s>] [--enemy-speed <i64>] \
         [--platform-count <i64>] [--pickup-count <i64>] [--level-width <i64>]"
    );
    std::process::exit(2);
}

fn parse_args() -> KitPlatformerRequest {
    let mut request: Option<KitPlatformerRequest> = None;
    let mut args = std::env::args().skip(1).peekable();
    fn take(flag: &str, args: &mut std::iter::Peekable<std::iter::Skip<std::env::Args>>) -> String {
        args.next().unwrap_or_else(|| {
            eprintln!("missing value for {flag}");
            usage();
        })
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-dir" => {
                let dir = take("--project-dir", &mut args);
                request = Some(KitPlatformerRequest::new(PathBuf::from(dir)));
            }
            "--scene-path" | "--scene-id" | "--seed" | "--jump-velocity" | "--gravity"
            | "--max-fall-speed" | "--enemy-speed" | "--platform-count" | "--pickup-count"
            | "--level-width" => {
                let value = take(&arg, &mut args);
                let req = request.as_mut().unwrap_or_else(|| {
                    eprintln!("{arg} needs --project-dir first");
                    usage();
                });
                match arg.as_str() {
                    "--scene-path" => req.scene_path = value,
                    "--scene-id" => req.scene_id = value,
                    "--seed" => {
                        req.seed = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --seed {value}");
                            usage();
                        })
                    }
                    "--jump-velocity" => {
                        req.jump_velocity = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --jump-velocity {value}");
                            usage();
                        })
                    }
                    "--gravity" => {
                        req.gravity = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --gravity {value}");
                            usage();
                        })
                    }
                    "--max-fall-speed" => {
                        req.max_fall_speed = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --max-fall-speed {value}");
                            usage();
                        })
                    }
                    "--enemy-speed" => {
                        req.enemy_speed = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --enemy-speed {value}");
                            usage();
                        })
                    }
                    "--platform-count" => {
                        req.platform_count = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --platform-count {value}");
                            usage();
                        })
                    }
                    "--pickup-count" => {
                        req.pickup_count = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --pickup-count {value}");
                            usage();
                        })
                    }
                    "--level-width" => {
                        req.level_width = value.parse().unwrap_or_else(|_| {
                            eprintln!("invalid --level-width {value}");
                            usage();
                        })
                    }
                    _ => unreachable!(),
                }
            }
            other if !other.starts_with('-') && request.is_none() => {
                request = Some(KitPlatformerRequest::new(PathBuf::from(other)));
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    request.unwrap_or_else(|| usage())
}

fn main() -> ExitCode {
    let request = parse_args();
    match run_kit_platformer(&request) {
        Ok(report) => {
            println!("scene_path={}", report.scene_path);
            println!("scene_id={}", report.scene_id);
            println!("seed={}", report.seed);
            println!("fragment_revision={}", report.fragment_revision);
            println!("final_revision={}", report.final_revision);
            println!("entity_count={}", report.entity_count);
            for surface in &report.surfaces {
                match surface.one_way {
                    Some(one_way) => println!(
                        "surface.{}={}(one_way={})",
                        surface.entity_id,
                        surface.kind.as_str(),
                        one_way
                    ),
                    None => println!(
                        "surface.{}={}(no collider)",
                        surface.entity_id,
                        surface.kind.as_str()
                    ),
                }
            }
            println!("undo_verified={}", report.undo_verified);
            println!("jump_mode_profile=game.PlatformProfile");
            println!(
                "jump_velocity={}",
                report.jump.jump_velocity.unwrap_or(f64::NAN)
            );
            println!("jump_unit={}", report.jump.jump_unit);
            println!("jump_provenance={}", report.jump.provenance);
            println!("gravity={:?}", report.jump.gravity);
            println!("max_fall_speed={:?}", report.jump.max_fall_speed);
            println!(
                "legacy_jump_force={:?} legacy_controls_jump={}",
                report.jump.legacy_jump_force, report.jump.legacy_controls_jump
            );
            println!("jump_note={}", report.jump.note);
            // Measured effect of the named parameter on the shared
            // integrator (same platform_step Play runs): default
            // 650 u/s vs the declared value, at the declared gravity.
            let baseline = measure_jump(650.0, request.gravity, request.max_fall_speed);
            let declared = measure_jump(
                request.jump_velocity,
                request.gravity,
                request.max_fall_speed,
            );
            println!(
                "apex_jump_velocity_650={:.2} apex_jump_velocity_declared={:.2} \
                 apex_delta={:.2} (world units, gravity={})",
                baseline.apex_height,
                declared.apex_height,
                declared.apex_height - baseline.apex_height,
                request.gravity
            );
            println!(
                "OK kit platformer jugable creado: salta, aterriza y atraviesa según superficie"
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("kit-platformer: {error}");
            ExitCode::FAILURE
        }
    }
}
