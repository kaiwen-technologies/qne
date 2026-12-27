//! `qne-module create <id> <folder>` and `qne-module check <folder>`.

use std::{env, path::Path, process::ExitCode};

use qne_module_cli::{check, create};

const USAGE: &str = "\
qne-module create <id> <folder>   writes a small module that runs, into a new folder
qne-module check <folder>         says what would keep the module from working in Qne

<id> has at least two parts, such as example.timer.";

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["create", id, folder] => match create(id, Path::new(folder)) {
            Ok(()) => {
                println!("{id} is in {folder}");
                ExitCode::SUCCESS
            }
            Err(problem) => {
                eprintln!("{problem}");
                ExitCode::FAILURE
            }
        },
        ["check", folder] => {
            let report = check(Path::new(folder));
            for problem in &report.problems {
                println!("problem: {problem}");
            }
            for note in &report.notes {
                println!("note: {note}");
            }
            if report.problems.is_empty() {
                println!("no problems found");
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
