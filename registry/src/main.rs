use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use memo_registry::http::{App, api, probes};
use memo_registry::store::Store;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

const PURGE_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(about = "memo device registry")]
struct Args {
    #[arg(long, env = "MEMO_REGISTRY_DB")]
    db: PathBuf,
    #[arg(long, default_value = "0.0.0.0:8080")]
    listen: SocketAddr,
    #[arg(long, default_value = "0.0.0.0:8081")]
    probe_listen: SocketAddr,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

async fn shutdown() {
    let mut terminate = signal(SignalKind::terminate()).expect("SIGTERM handler installs");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let app = Arc::new(App {
        store: Store::open(&args.db)?,
        clock: Box::new(now),
    });

    let purger = app.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(PURGE_INTERVAL);
        loop {
            interval.tick().await;
            if let Err(error) = purger.store.purge(now()) {
                eprintln!("purge failed: {error}");
            }
        }
    });

    let api_listener = TcpListener::bind(args.listen).await?;
    let probe_listener = TcpListener::bind(args.probe_listen).await?;
    eprintln!(
        "memo-registry: API on {}, probes on {}",
        args.listen, args.probe_listen
    );
    let api_server = axum::serve(api_listener, api(app.clone())).with_graceful_shutdown(shutdown());
    let probe_server = axum::serve(probe_listener, probes(app)).with_graceful_shutdown(shutdown());
    tokio::try_join!(async { api_server.await }, async { probe_server.await })?;
    Ok(())
}
