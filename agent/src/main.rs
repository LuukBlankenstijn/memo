use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use clap::Parser;
use memo_agent::config::{Config, Paths};
use memo_agent::https::HttpsRegistry;
use memo_agent::reconcile::{CycleError, Reconciler};
use memo_agent::state::StateFile;
use memo_agent::syncthing::Syncthing;
use memo_agent::{calendar, reminders};

const FIRST_BACKOFF: Duration = Duration::from_secs(1);

#[derive(Parser)]
#[command(
    about = "memo agent: keeps Syncthing's devices and memo folder in line with the registry"
)]
struct Args {
    #[arg(long)]
    config: PathBuf,
    #[arg(long, help = "Run one cycle and exit")]
    once: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let config = match Config::load(&args.config, &Paths::from_env()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let state_file = StateFile::new(config.state_file.clone());
    let registry = HttpsRegistry::new(config.registry.clone());
    let mut reconciler = Reconciler::new(&config.membership, &registry, &state_file);

    if args.once {
        let syncthing = connect(&config);
        return match reconciler.run(syncthing.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        };
    }

    if config.reminders {
        reminders::spawn(
            config.membership.folder.path.clone(),
            StateFile::new(config.state_file.clone()),
            zbus::blocking::Connection::session,
        );
    }
    if let Some(calendar) = &config.calendar {
        calendar::spawn(
            config.membership.folder.path.clone(),
            StateFile::new(config.state_file.clone()),
            calendar.clone(),
        );
    }

    let mut backoff = FIRST_BACKOFF;
    loop {
        let syncthing = connect(&config);
        let wait = match reconciler.run(syncthing.as_ref()) {
            Ok(()) => {
                backoff = FIRST_BACKOFF;
                config.poll_interval
            }
            Err(CycleError::SyncthingUnavailable(detail)) => {
                if backoff == FIRST_BACKOFF {
                    eprintln!("warning: {detail}; retrying with backoff");
                }
                let wait = backoff;
                backoff = (backoff * 2).min(config.poll_interval);
                wait
            }
            Err(error) => {
                eprintln!("error: {error}");
                backoff = FIRST_BACKOFF;
                config.poll_interval
            }
        };
        thread::sleep(wait);
    }
}

fn connect(config: &Config) -> Option<Syncthing> {
    Syncthing::new(&config.syncthing)
        .inspect_err(|error| eprintln!("warning: {error}"))
        .ok()
}
