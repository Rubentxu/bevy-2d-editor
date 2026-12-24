//! `editor-playtest-cli` — batch playtest over replay JSON
//! files (TASK-254). Thin wrapper over
//! [`editor_application::playtest_cli`]; see that module for the
//! output/exit-code contract.

use editor_application::playtest_cli::execute;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = execute(args);
    print!("{}", result.stdout);
    eprint!("{}", result.stderr);
    std::process::exit(result.exit_code);
}
