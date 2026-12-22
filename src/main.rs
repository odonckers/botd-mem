//! `botd-mem`: serves memories, installs its service, and backs them up.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;
use std::process::ExitCode;

use botd_mem::cli::{Cli, Command, Service};
use botd_mem::service::{self, Unit};
use botd_mem::{Daemon, Layout, StartError, config};
use clap::Parser;

/// Exit statuses besides 0, clap's 2 for usage, and 1 for any other failure.
const INVALID_CONFIG: u8 = 3;
/// Another botd-mem serves on the socket. The service units treat it as success.
const ALREADY_RUNNING: u8 = 4;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let layout = match Layout::from_env() {
        Ok(layout) => layout,
        Err(e) => return fail(e),
    };
    let done = match cli.command {
        Command::Serve => return serve(&layout),
        Command::Service(Service::Install) => std::env::current_exe()
            .map_err(|e| format!("finding this executable: {e}"))
            .and_then(|exe| service::install(&exe)),
        Command::Service(Service::Uninstall) => service::uninstall(Unit::BotdMem),
        Command::Backup { to } => backup(&layout, &to),
        Command::Restore { from } => restore(&layout, &from),
        Command::Paths => {
            for (what, path) in [
                ("config", &layout.config),
                ("minds", &layout.minds),
                ("log", &layout.log),
                ("index", &layout.index),
                ("socket", &layout.socket),
            ] {
                println!("{what}\t{}", path.display());
            }
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

fn fail(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("botd-mem: {message}");
    ExitCode::FAILURE
}

/// Serves on the socket until SIGINT or SIGTERM.
fn serve(layout: &Layout) -> ExitCode {
    let settings = match config::load(&layout.config) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("botd-mem: {e}");
            return ExitCode::from(INVALID_CONFIG);
        }
    };
    match layout.move_from_botmemd() {
        Ok(moved) => {
            for (from, to) in moved {
                eprintln!("botd-mem: moved {} to {}", from.display(), to.display());
            }
        }
        Err(e) => return fail(format!("moving botmemd's memories: {e}")),
    }
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(e) => return fail(format!("starting the async runtime: {e}")),
    };
    runtime.block_on(async {
        let daemon = match Daemon::start(layout, settings) {
            Ok(daemon) => daemon,
            Err(e @ StartError::AlreadyRunning { .. }) => {
                eprintln!("botd-mem: {e}");
                return ExitCode::from(ALREADY_RUNNING);
            }
            Err(e) => return fail(e),
        };
        eprintln!("botd-mem: serving on {}", daemon.socket().display());
        daemon.run(shutdown()).await;
        ExitCode::SUCCESS
    })
}

/// Completes on SIGINT or SIGTERM.
async fn shutdown() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut int), Ok(mut term)) = (
        signal(SignalKind::interrupt()),
        signal(SignalKind::terminate()),
    ) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = int.recv() => {}
        _ = term.recv() => {}
    }
}

/// Whether a server takes connections on the socket.
fn serving(layout: &Layout) -> bool {
    std::os::unix::net::UnixStream::connect(&layout.socket).is_ok()
}

/// Copies the minds and the priming log into `to`, which must not exist.
/// The index is left out: botd-mem builds it again from the minds.
fn backup(layout: &Layout, to: &Path) -> Result<(), String> {
    if present(to)? {
        return Err(format!("{} already exists", to.display()));
    }
    botd_mem::private_dir(to).map_err(|e| format!("creating {}: {e}", to.display()))?;
    if present(&layout.minds)? {
        copy_tree(&layout.minds, &to.join("minds"))?;
    }
    if present(&layout.log)? {
        copy(&layout.log, &to.join("primings.jsonl"))?;
    }
    println!("backed up to {}", to.display());
    Ok(())
}

/// Puts back what [`backup`] wrote, into a botd-mem that is not running
/// and holds no memories, so nothing is overwritten.
fn restore(layout: &Layout, from: &Path) -> Result<(), String> {
    if serving(layout) {
        return Err("botd-mem is running; stop it first".to_owned());
    }
    let holds_memories = !empty_minds(&layout.minds)
        .map_err(|e| format!("checking {}: {e}", layout.minds.display()))?;
    if holds_memories {
        return Err(format!(
            "{} already holds memories; move it aside first",
            layout.minds.display()
        ));
    }
    let minds = from.join("minds");
    if !minds.is_dir() {
        return Err(format!("{} holds no backup", from.display()));
    }
    let log = from.join("primings.jsonl");
    let has_log = present(&log)?;
    if has_log {
        check_file(&log)?;
        if present(&layout.log)? {
            return Err(format!(
                "{} already exists; move it aside first",
                layout.log.display()
            ));
        }
    }
    copy_tree(&minds, &layout.minds)?;
    if has_log {
        copy(&log, &layout.log)?;
    }
    println!("restored from {}", from.display());
    Ok(())
}

fn present(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("checking {}: {e}", path.display())),
    }
}

fn empty_minds(dir: &Path) -> io::Result<bool> {
    match dir.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Ok(false),
        Ok(_) => {}
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || fs::read_dir(entry.path())?.next().is_some() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn check_file(path: &Path) -> Result<(), String> {
    let meta = path
        .symlink_metadata()
        .map_err(|e| format!("checking {}: {e}", path.display()))?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(format!(
            "refusing linked or special file {}",
            path.display()
        ));
    }
    Ok(())
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    check_file(from)?;
    if let Some(parent) = to.parent() {
        botd_mem::private_dir(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    let mut source = File::open(from).map_err(|e| format!("opening {}: {e}", from.display()))?;
    let mut target = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(to)
        .map_err(|e| format!("creating {}: {e}", to.display()))?;
    io::copy(&mut source, &mut target)
        .map(drop)
        .map_err(|e| format!("copying {}: {e}", from.display()))
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if !from.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        return Err(format!(
            "expected an unlinked directory at {}",
            from.display()
        ));
    }
    botd_mem::private_dir(to).map_err(|e| format!("creating {}: {e}", to.display()))?;
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("reading {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading {}: {e}", from.display()))?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if entry
            .file_type()
            .map_err(|e| format!("reading {}: {e}", path.display()))?
            .is_dir()
        {
            copy_tree(&path, &target)?;
        } else {
            copy(&path, &target)?;
        }
    }
    Ok(())
}
