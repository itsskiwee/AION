use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        eprintln!("usage: cargo xtask <build|run|test|check>");
        return ExitCode::from(2);
    };
    match command.as_str() {
        "build" => build(),
        "run" => {
            eprintln!("xtask run is not implemented yet");
            ExitCode::from(2)
        }
        "test" => {
            eprintln!("xtask test is not implemented yet");
            ExitCode::from(2)
        }
        "check" => {
            eprintln!("xtask check is not implemented yet");
            ExitCode::from(2)
        }
        _ => {
            eprintln!("unknown xtask command: {command}");
            ExitCode::from(2)
        }
    }
}

fn build() -> ExitCode {
    run_cargo(&["build", "--release", "-p", "aion-kernel", "--target", "x86_64-unknown-none"])
        .and_then(|_| run_cargo(&["build", "--release", "-p", "aion-loader-uefi", "--target", "x86_64-unknown-uefi"]))
        .map_or_else(|code| code, |_| ExitCode::SUCCESS)
}

fn run_cargo(args: &[&str]) -> Result<(), ExitCode> {
    let status = Command::new("cargo").args(args).status().map_err(|error| {
        eprintln!("failed to start cargo: {error}");
        ExitCode::FAILURE
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(ExitCode::from(status.code().unwrap_or(1) as u8))
    }
}
