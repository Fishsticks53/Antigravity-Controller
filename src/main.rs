mod agy;
mod server;

use std::{fs, io, path::PathBuf, sync::Mutex};

use rmcp::{ServiceExt, transport::stdio};

/// Log file: `AGYCTL_LOG`, else `%LOCALAPPDATA%\agyctl\agyctl.log`. stdout is the MCP
/// channel, so nothing may log there.
fn open_log() -> io::Result<fs::File> {
    let path = match std::env::var_os("AGYCTL_LOG") {
        Some(p) => PathBuf::from(p),
        None => {
            let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
                io::Error::other("set AGYCTL_LOG or LOCALAPPDATA for the log file")
            })?;
            PathBuf::from(base).join("agyctl").join("agyctl.log")
        }
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::OpenOptions::new().create(true).append(true).open(path)
}

fn main() {
    let log = match open_log() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("agyctl: cannot open log file: {e}");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt()
        .with_writer(Mutex::new(log))
        .with_ansi(false)
        .init();

    let agy = std::env::var("AGYCTL_AGY").unwrap_or_else(|_| "agy".to_string());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), agy = %agy, "agyctl starting");

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let result = rt.block_on(async {
        let running = server::Agyctl::new(agy).serve(stdio()).await?;
        running.waiting().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    if let Err(e) = &result {
        tracing::error!(error = %e, "agyctl stopped with error");
    }
    tracing::info!("agyctl stopped");
    // A pending stdin read cannot be cancelled; don't let runtime drop wait for it.
    rt.shutdown_background();
    std::process::exit(if result.is_ok() { 0 } else { 1 });
}
