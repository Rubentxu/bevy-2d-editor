//! `editor-build-cli` — build a playable Linux folder from a
//! project + precompiled player template (TASK-580).
//! Thin wrapper over [`editor_application::doctor::game_build_cli`];
//! see that module for the output/exit-code contract.

use editor_application::doctor::game_build_cli::execute;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("--version" | "-V")) {
        println!("editor-build-cli {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let result = execute(args);
    print!("{}", result.stdout);
    eprint!("{}", result.stderr);
    std::process::exit(result.exit_code);
}
