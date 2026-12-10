//! Enva binary entry point.

use clap::Parser;
use enva::cli::Cli;

fn main() {
    let cli = Cli::parse();
    enva::commands::init_tracing(&cli);
    if let Err(error) = enva::commands::run(cli) {
        let message = error.to_string();
        if !message.is_empty() {
            eprintln!("Error: {message}");
        }
        std::process::exit(enva::commands::exit_code(error.as_ref()));
    }
}
