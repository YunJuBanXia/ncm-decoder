use std::process::ExitCode;

use clap::Parser;
use ncm_decoder::{batch, cli::Args};

fn main() -> ExitCode {
    let args = Args::parse();
    if let Err(error) = args.validate() {
        error.exit();
    }

    // A future configuration reader can provide its thread setting here.
    let configured_threads = None;
    let results = match batch::run(&args, configured_threads) {
        Ok(results) => results,
        Err(error) => {
            eprintln!("Error: {error:#}");
            return ExitCode::FAILURE;
        }
    };

    if results.is_empty() {
        println!("No NCM files found.");
        return ExitCode::SUCCESS;
    }

    let mut failed = 0;
    for item in &results {
        match &item.result {
            Ok(output) => println!("{} -> {}", item.input.display(), output.display()),
            Err(error) => {
                failed += 1;
                eprintln!("Failed to decode {}: {error:#}", item.input.display());
            }
        }
    }
    println!(
        "Decoded {} file(s); {failed} failed.",
        results.len() - failed
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
