use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use memo_core::{ErrorReply, Reply, Store, SystemEnvironment};
use serde::Serialize;

const USAGE: &str = "\
usage: memo [--data DIR] [REQUEST | watch]

  REQUEST   answer one JSON request with one JSON line
  watch     print one JSON line per batch of changes in the data folder
  (none)    answer JSON requests read line by line from stdin

The data folder defaults to $XDG_DATA_HOME/memo (~/.local/share/memo).
";

enum Mode {
    Request(String),
    Watch,
    Stdin,
}

fn default_data_dir() -> Option<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(data_home.join("memo"))
}

fn parse_args(mut args: Vec<String>) -> Option<(PathBuf, Mode)> {
    let data = if args.first().is_some_and(|arg| arg == "--data") {
        let dir = args.get(1)?.into();
        args.drain(..2);
        dir
    } else {
        default_data_dir()?
    };
    let mode = match args.as_slice() {
        [] => Mode::Stdin,
        [command] if command == "watch" => Mode::Watch,
        [command] if command.starts_with('-') => return None,
        [request] => Mode::Request(request.clone()),
        _ => return None,
    };
    Some((data, mode))
}

fn print_line(value: &impl Serialize) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    writeln!(out)?;
    out.flush()
}

fn main() -> ExitCode {
    let Some((data, mode)) = parse_args(std::env::args().skip(1).collect()) else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let store = match Store::open(&data, Box::new(SystemEnvironment)) {
        Ok(store) => store,
        Err(error) => {
            let _ = print_line(&ErrorReply::from(&error));
            return ExitCode::FAILURE;
        }
    };
    match mode {
        Mode::Request(request) => {
            let reply = store.handle_json(&request);
            if print_line(&reply).is_err() || matches!(reply, Reply::Error(_)) {
                return ExitCode::FAILURE;
            }
        }
        Mode::Stdin => {
            for line in io::stdin().lock().lines() {
                let Ok(line) = line else {
                    return ExitCode::FAILURE;
                };
                if line.trim().is_empty() {
                    continue;
                }
                if print_line(&store.handle_json(&line)).is_err() {
                    return ExitCode::FAILURE;
                }
            }
        }
        Mode::Watch => {
            let watching = store.watch(|changes| {
                let printed = match changes {
                    Ok(changes) => print_line(&changes),
                    Err(error) => print_line(&ErrorReply::from(&error)),
                };
                if printed.is_err() {
                    std::process::exit(0);
                }
            });
            let _watch = match watching {
                Ok(watch) => watch,
                Err(error) => {
                    let _ = print_line(&ErrorReply::from(&error));
                    return ExitCode::FAILURE;
                }
            };
            loop {
                std::thread::park();
            }
        }
    }
    ExitCode::SUCCESS
}
