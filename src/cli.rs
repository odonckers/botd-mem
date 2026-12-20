//! The `botd-mem` command line, kept apart from `main` so the manual page
//! test reads the same definition the binary parses.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// The memory server botd uses by default: each memory a Markdown file,
/// served over botd's memory protocol on a Unix socket.
#[derive(Parser, Debug)]
#[command(name = "botd-mem", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Serve in the foreground until SIGINT or SIGTERM. On its first start
    /// it moves botmemd's memories to botd-mem's folders.
    Serve,
    /// Install or remove botd-mem's user service.
    #[command(subcommand)]
    Service(Service),
    /// Copy every mind and the priming log into a new folder.
    Backup {
        /// The folder to write. It must not exist yet.
        to: PathBuf,
    },
    /// Put back the minds and priming log a backup wrote. botd-mem must not
    /// be running, and it must hold no memories yet.
    Restore {
        /// The folder `botd-mem backup` wrote.
        from: PathBuf,
    },
    /// Print where botd-mem keeps its configuration, memories, log, index
    /// and socket.
    Paths,
}

#[derive(Subcommand, Debug)]
pub enum Service {
    /// Register `botd-mem serve` as a user service: a systemd user unit on
    /// Linux, a launchd agent on macOS. Removes botmemd's service if it is
    /// installed. Prints how to start it.
    Install,
    /// Stop botd-mem's user service and remove it.
    Uninstall,
}
