//! `editor-playtest-cli` — batch playtest over replay JSON
//! files (TASK-254). Thin wrapper over
//! [`editor_application::playtest_cli`]; see that module for the
//! output/exit-code contract.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use editor_application::playtest_cli::execute;
    use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if matches!(args.first().map(String::as_str), Some("--version" | "-V")) {
            println!("editor-playtest-cli {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        let result = execute(args, &BevyDocumentPlayback);
        print!("{}", result.stdout);
        eprint!("{}", result.stderr);
        std::process::exit(result.exit_code);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    imp::main();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
