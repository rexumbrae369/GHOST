//! `ghost`: the GHOST command line.

/// Shadows `std::println!` for every module below. The std macro panics when stdout is a closed
/// pipe (`ghost trace | head`); this one exits quietly instead. SIGPIPE stays ignored, so a client
/// that disconnects from `ghost serve` is an error on that connection, not a dead server.
macro_rules! println {
    () => { $crate::out::line(format_args!("")) };
    ($($arg:tt)*) => { $crate::out::line(format_args!($($arg)*)) };
}

mod cli;
mod commands;
mod config;
mod out;
mod stack;

use std::process::ExitCode;

use clap::Parser;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    match commands::dispatch(cli).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("ghost: {e}");
            ExitCode::from(2)
        }
    }
}
