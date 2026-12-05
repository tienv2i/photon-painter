use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use fw_observe::DebugRouter;
use painter_host::{default_identity, start_host};

#[derive(Parser)]
struct Cli {
    #[arg(long)]
    profile: Option<String>,
    #[arg(long)]
    sandbox_dir: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let (id, paths) = default_identity(
        cli.profile.as_deref(),
        cli.sandbox_dir,
        cli.instance.as_deref(),
    )
    .expect("identity");
    let mut host = start_host(rt.handle(), id, paths, "headless", DebugRouter::headless())
        .expect("start headless host");
    rt.block_on(async move {
        let _ = host.quit_rx.changed().await;
    });
    ExitCode::SUCCESS
}
