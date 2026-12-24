//! `editor-doctor-cli` — batch Asset/Motion Doctor (TASK-230,
//! C24). Thin wrapper over [`editor_application::doctor_cli`];
//! see that module for the output/exit-code contract.

use editor_application::doctor_cli::execute;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = execute(args);
    print!("{}", result.stdout);
    eprint!("{}", result.stderr);
    std::process::exit(result.exit_code);
}
