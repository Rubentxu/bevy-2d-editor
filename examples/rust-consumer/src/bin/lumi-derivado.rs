//! `lumi-derivado` binary (TASK-631, KIT-04): thin CLI over
//! [`rust_consumer::segundo_juego::derivar_campana`]. Copies
//! the campaign project onto a derived copy (originals are
//! only read), adds the shared platform kit to every level and
//! prints the scene-by-scene reconciliation written to
//! `derivacion-631.json` inside the derived project.

use std::path::PathBuf;
use std::process::ExitCode;

use rust_consumer::segundo_juego::derivar_campana;

fn usage() -> ! {
    eprintln!("usage: lumi-derivado --origen <campana-dir> --destino <dir>");
    std::process::exit(2);
}

fn parse_args() -> (PathBuf, PathBuf) {
    let mut origen: Option<PathBuf> = None;
    let mut destino: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--origen" | "--destino" => {
                let value = args.next().unwrap_or_else(|| {
                    eprintln!("missing value for {arg}");
                    usage();
                });
                if arg == "--origen" {
                    origen = Some(PathBuf::from(value));
                } else {
                    destino = Some(PathBuf::from(value));
                }
            }
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
    }
    (origen.unwrap_or_else(|| usage()), destino.unwrap_or_else(|| usage()))
}

fn main() -> ExitCode {
    let (origen, destino) = parse_args();
    match run(&origen, &destino) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lumi-derivado: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(origen: &std::path::Path, destino: &std::path::Path) -> Result<(), String> {
    let informe = derivar_campana(origen, destino)?;
    println!("kit={}", informe.kit);
    println!("nota_origen={}", informe.nota_origen);
    for fila in &informe.filas {
        println!(
            "escena={} archivo={} entidades={} sin_cambio={} migradas={} anadidos={} hash_origen={} hash_derivado={}",
            fila.escena,
            fila.archivo,
            fila.entidades_derivadas,
            fila.entidades_sin_cambio,
            fila.entidades_migradas.join(","),
            fila.componentes_anadidos.join(","),
            fila.hash_origen,
            fila.hash_derivado
        );
    }
    println!("OK proyecto derivado: {} escenas cotejadas", informe.filas.len());
    Ok(())
}
