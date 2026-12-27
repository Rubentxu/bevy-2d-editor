//! `kits-combinados` binary (TASK-597, KIT-02 R22): thin CLI over
//! [`kits_combinados::run_combination`]. Combines two kits that
//! reuse the built-in `platformer_jump` recipe in one project,
//! materializes two instances from the same generator, plays
//! both per tick, mutates one and proves the other untouched,
//! then prints one `RESULT` line per acceptance criterion.
//!
//! Play the generated scenes afterwards with the shipped runner:
//! `play-scene --scene <instancia-a.scene.json> --inputs "J,.,..." --trace`
//! (see README.md).

use std::path::PathBuf;
use std::process::ExitCode;

use kits_combinados::{CombineRequest, run_combination};

fn usage() -> ! {
    eprintln!("usage: kits-combinados --project-dir <dir> [--example-root <dir>]");
    std::process::exit(2);
}

fn parse_args() -> CombineRequest {
    let mut project_dir: Option<PathBuf> = None;
    let mut example_root: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1).peekable();
    fn take(flag: &str, args: &mut std::iter::Peekable<std::iter::Skip<std::env::Args>>) -> String {
        args.next().unwrap_or_else(|| {
            eprintln!("missing value for {flag}");
            usage();
        })
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-dir" => project_dir = Some(PathBuf::from(take("--project-dir", &mut args))),
            "--example-root" => {
                example_root = Some(PathBuf::from(take("--example-root", &mut args)))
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
    let project_dir = project_dir.unwrap_or_else(|| usage());
    let example_root = example_root.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    CombineRequest::new(project_dir, example_root)
}

fn main() -> ExitCode {
    let request = parse_args();
    match run_combination(&request) {
        Ok(report) => {
            println!(
                "RESULT ac1_compatibles=ok kits={} receta_compartida=platformer_jump",
                report.installed_pair.join(",")
            );
            println!(
                "RESULT ac1_incompatible=ok conflicto=\"{}\" sin_escritura={}",
                report.clash_conflict, report.clash_store_unchanged
            );
            for (label, inst) in [("a", &report.instance_a), ("b", &report.instance_b)] {
                println!(
                    "RESULT instancia_{} escena={} id={} entidades={} velocity={:.1} \
                     apex={:.2} pasos_aire={} aterriza={} y_final={:.2} revision={}",
                    label,
                    inst.scene_path,
                    inst.scene_id,
                    inst.entity_count,
                    inst.play.jump_velocity,
                    inst.play.apex_height,
                    inst.play.air_steps,
                    inst.play.landed,
                    inst.play.final_y,
                    inst.revision
                );
            }
            println!(
                "RESULT independencia=ok mutada_a_velocity={:.1} apex_a_tras_mutar={:.2} \
                 b_bytes_intactos={} b_apex_intacto={}",
                report.mutated_a_jump_velocity,
                report.mutated_a_apex,
                report.b_bytes_unchanged_by_mutation,
                report.b_apex_unchanged_by_mutation
            );
            println!(
                "RESULT ac2_historico=ok version={}",
                report.historico_version_read
            );
            println!(
                "RESULT ac2_galeria_sin_deps=bloqueada faltante=\"{}\" sin_escritura={}",
                report.gallery_missing_dep_blocker, report.gallery_preview_wrote_nothing
            );
            println!(
                "RESULT ac3_retiro=ok escena_a_intacta_tras_retirar_uno={} kits_finales={}",
                report.manual_edit_preserved_on_uninstall,
                report.final_kit_ids.join(",")
            );
            println!(
                "RESULT ac3_dependiente=protegido rechazo=\"{}\"",
                report.dependent_refusal
            );
            println!(
                "OK combinados: una receta builtin, dos kits, dos instancias que saltan \
                 y aterrizan con estado independiente"
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("kits-combinados: {error}");
            ExitCode::FAILURE
        }
    }
}
