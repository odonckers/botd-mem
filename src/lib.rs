//! botd-mem, the memory server botd uses by default. It keeps each memory
//! as a Markdown file, fills Priming's layers from them, and serves botd's
//! memory protocol on an owner-only Unix socket with `botd-memory-server`.

pub mod cli;
pub mod config;
mod file;
mod index;
mod log;
mod paths;
pub mod priming;
pub mod service;
mod store;
mod times;

use std::fmt;
use std::fs::{self, DirBuilder};
use std::future::Future;
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use botd_memory_server::body::{EditBody, ImportBody, RememberBody};
use botd_memory_server::curation::{Exported, Imported, ListQuery, Page};
pub use botd_memory_server::memory;
use botd_memory_server::{ApiError, BindError, Call, Server, ServerInfo, Socket};
use uuid::Uuid;

use crate::memory::{Memory, Mind};
pub use crate::paths::Layout;
use crate::priming::{Layers, PrimeRequest};
use crate::store::Store;

/// How botd-mem fills a priming: the `[priming]` table of its
/// `config.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Percent of weight each fresh citation adds to a match.
    pub citation_weight: u16,
    pub citation_half_life: Duration,
    pub recent_window: Duration,
    pub due_window: Duration,
    /// How many characters of the event the cued layer searches with.
    pub search_chars: usize,
}

#[derive(Debug)]
pub enum StartError {
    /// Another botd-mem answers on the socket.
    AlreadyRunning {
        socket: PathBuf,
    },
    Io {
        doing: String,
        error: io::Error,
    },
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning { socket } => {
                write!(f, "another botd-mem is serving on {}", socket.display())
            }
            Self::Io { doing, error } => write!(f, "{doing}: {error}"),
        }
    }
}

impl std::error::Error for StartError {}

impl From<BindError> for StartError {
    fn from(e: BindError) -> Self {
        match e {
            BindError::AlreadyRunning { socket } => Self::AlreadyRunning { socket },
            BindError::Io { doing, error } => Self::Io { doing, error },
        }
    }
}

fn failed(doing: impl fmt::Display) -> impl FnOnce(io::Error) -> StartError {
    move |error| StartError::Io {
        doing: doing.to_string(),
        error,
    }
}

// Rust prefers the library's inherent Socket::bind_scoped when available.
// Remove this fallback once the minimum published dependency provides it.
#[allow(
    dead_code,
    reason = "unused when built against a scoped server library"
)]
trait LegacySocket: Sized {
    fn bind_scoped(path: &Path, policy: &Path) -> Result<Self, BindError>;
}

impl LegacySocket for Socket {
    fn bind_scoped(_: &Path, _: &Path) -> Result<Self, BindError> {
        Err(BindError::Io {
            doing: "scoped memory access requires a compatible botd-memory-server".to_owned(),
            error: io::ErrorKind::Unsupported.into(),
        })
    }
}

fn bind(layout: &Layout) -> Result<Socket, StartError> {
    match std::env::var_os("BOTD_MEM_ACCESS_FILE") {
        Some(policy) => Socket::bind_scoped(&layout.socket, Path::new(&policy)),
        None => Socket::bind(&layout.socket),
    }
    .map_err(Into::into)
}

/// A started botd-mem: the index is open and the socket bound.
pub struct Daemon {
    socket: Socket,
    store: Store,
}

impl Daemon {
    /// Binds the socket, readable and writable by its owner only, and opens
    /// the index. A socket that takes no connection is a dead server's
    /// and is replaced; one that takes a connection means botd-mem is
    /// running and is refused.
    /// Call it inside a Tokio runtime.
    pub fn start(layout: &Layout, settings: Settings) -> Result<Self, StartError> {
        Self::open(layout, settings, bind(layout)?)
    }

    /// Start the CLI server, migrating legacy data only after policy validation
    /// and exclusive socket binding. Call inside a Tokio runtime.
    pub fn start_migrating(layout: &Layout, settings: Settings) -> Result<Self, StartError> {
        let socket = bind(layout)?;
        for (from, to) in layout
            .move_from_botmemd()
            .map_err(failed("moving botmemd's memories"))?
        {
            eprintln!("botd-mem: moved {} to {}", from.display(), to.display());
        }
        Self::open(layout, settings, socket)
    }

    fn open(layout: &Layout, settings: Settings, socket: Socket) -> Result<Self, StartError> {
        for dir in [&layout.minds, &layout.minds.join("person")] {
            private_dir(dir).map_err(failed(format!("creating {}", dir.display())))?;
        }
        let store = Store::open(layout, settings)
            .map_err(failed(format!("opening {}", layout.index.display())))?;
        Ok(Self { socket, store })
    }

    pub fn socket(&self) -> &Path {
        self.socket.path()
    }

    /// Serves until `shutdown` completes, then removes the socket.
    pub async fn run(self, shutdown: impl Future<Output = ()>) {
        let info = ServerInfo {
            name: "botd-mem",
            version: env!("CARGO_PKG_VERSION"),
            policy_version: priming::POLICY_VERSION,
        };
        botd_memory_server::serve(BotdMem(Mutex::new(self.store)), info, self.socket, shutdown)
            .await;
    }
}

/// The store as a memory server: one call at a time.
struct BotdMem(Mutex<Store>);

impl BotdMem {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Server for BotdMem {
    const CALLS: &'static [Call] = &Call::ALL;

    fn prime(&self, agent: &Mind, request: &PrimeRequest) -> Result<Layers, ApiError> {
        self.store().prime(agent, request)
    }

    fn remember(&self, agent: &Mind, body: RememberBody) -> Result<Uuid, ApiError> {
        self.store().remember(agent, body)
    }

    fn list(&self, mind: &Mind, query: &ListQuery) -> Result<Page, ApiError> {
        self.store().list(mind, query)
    }

    fn read(&self, mind: &Mind, id: Uuid) -> Result<Memory, ApiError> {
        self.store().read(mind, id)
    }

    fn edit(&self, mind: &Mind, id: Uuid, body: EditBody) -> Result<Memory, ApiError> {
        self.store().edit(mind, id, body)
    }

    fn pin(&self, mind: &Mind, id: Uuid, pinned: bool) -> Result<Memory, ApiError> {
        self.store().pin(mind, id, pinned)
    }

    fn forget(&self, mind: &Mind, id: Uuid) -> Result<(), ApiError> {
        self.store().forget(mind, id)
    }

    fn export(&self, mind: &Mind) -> Result<Exported, ApiError> {
        self.store().export(mind)
    }

    fn import(&self, mind: &Mind, body: ImportBody) -> Result<Imported, ApiError> {
        self.store().import(mind, body)
    }
}

fn require_directory(dir: &Path) -> io::Result<()> {
    if dir.symlink_metadata()?.is_dir() {
        Ok(())
    } else {
        Err(io::Error::other(
            "Expected a directory without a symbolic link.",
        ))
    }
}

/// Creates `dir` readable only by its owner, or narrows an existing one.
/// Refuses a symbolic link at the final component.
pub fn private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    require_directory(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}
