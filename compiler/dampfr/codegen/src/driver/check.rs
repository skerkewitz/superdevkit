//! `dampfr check`: the front end over the files, as `dampf check` runs it (the `check` half of
//! `dampf.Main`). First every file on its own, so that a construct dampf does not take in one does
//! not hide the problems of the next; then the files that passed, together: what only the whole
//! program shows (calls of functions defined nowhere, double definitions, recursion, the rules of
//! the interrupt handlers). The same lines on stderr and the same exit code as dampf's: 0 when
//! all pass, 1 when one does not, 2 for wrong arguments.

use std::process::ExitCode;

use dampfr_frontend::front_end::{self, Source};
use dampfr_mir::context_copies;

use crate::driver::{arguments, compiler};

const SUBSET: &str = "note: dampf accepts a subset of C: docs/subset.md";

/// Runs `check` with the arguments after it.
pub fn check(args: &[String]) -> ExitCode {
    let arguments = match arguments::read_for_check(args) {
        Ok(arguments) => arguments,
        Err(failure) => {
            eprintln!("{}", failure.text());
            return ExitCode::from(failure.exit_code());
        }
    };
    let sources = compiler::sources(&arguments);
    let mut outside_subset = false;
    let mut passed: Vec<Source> = Vec::new();
    for source in &sources {
        match front_end::file(source) {
            Ok(warnings) => {
                eprintln!("ok      {}", source.path);
                for (pos, message) in warnings {
                    eprintln!("        {pos}: warning: {message}");
                }
                passed.push(source.clone());
            }
            Err(errors) => {
                eprintln!("FAILS   {}", errors[0]);
                for error in &errors[1..] {
                    eprintln!("        {error}");
                }
                outside_subset |= errors.iter().any(|e| e.subset);
            }
        }
    }
    eprintln!("{} of {} file(s) pass the front end", passed.len(), sources.len());
    let mut whole = true;
    if !passed.is_empty() {
        let together = front_end::program(&passed).and_then(|mut checked| {
            let entry = &arguments.entry;
            let defined = checked.program.functions.iter().any(|f| &f.name == entry && f.body.is_some());
            if defined {
                context_copies::run(&mut checked.program, entry).map_err(|e| vec![front_end::Error::at(e.pos, e.msg)])?;
            }
            Ok(())
        });
        match together {
            Ok(()) => eprintln!("the {} file(s) together: ok", passed.len()),
            Err(errors) => {
                whole = false;
                eprintln!("FAILS   {}   (the {} file(s) together)", errors[0], passed.len());
                outside_subset |= errors.iter().any(|e| e.subset);
            }
        }
    }
    if outside_subset {
        eprintln!("{SUBSET}");
    }
    if passed.len() == sources.len() && whole { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

