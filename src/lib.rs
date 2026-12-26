//! botd-mem, the memory server botd uses by default. It keeps each memory
//! as a Markdown file, fills Priming's layers from them, and serves botd's
//! memory protocol on an owner-only Unix socket with `botd-memory-server`.

pub mod cli;
mod paths;
pub mod service;

pub use memlib::{Settings, config, memory, priming, private_dir};
use memlib::{Store, StorePaths};

use std::fmt;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use botd_memory_server::body::{EditBody, ImportBody, RememberBody};
use botd_memory_server::curation::{Exported, Imported, ListQuery, Page};
use botd_memory_server::{ApiError, BindError, Call, Code, Server, ServerInfo, Socket};
use uuid::Uuid;

use crate::memory::{Memory, Mind};
pub use crate::paths::Layout;
use crate::priming::{Layers, PrimeRequest};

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
    minds: PathBuf,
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
        let paths = StorePaths {
            minds: layout.minds.clone(),
            index: layout.index.clone(),
            log: layout.log.clone(),
        };
        let store = Store::open(&paths, settings)
            .map_err(failed(format!("opening {}", layout.index.display())))?;
        Ok(Self {
            socket,
            store,
            minds: paths.minds,
        })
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
        botd_memory_server::serve(
            BotdMem {
                store: Mutex::new(self.store),
                minds: self.minds,
            },
            info,
            self.socket,
            shutdown,
        )
        .await;
    }
}

/// The store as a memory server: one call at a time.
struct BotdMem {
    store: Mutex<Store>,
    minds: PathBuf,
}

impl BotdMem {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn writer(&self, mind: &Mind) -> Result<MutexGuard<'_, Store>, ApiError> {
        let store = self.store();
        let dir = self.minds.join(mind.as_str());
        match dir.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(store),
            Err(e) => return Err(e.into()),
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(ApiError::new(Code::Internal, "Invalid mind directory.")),
        }
        for entry in dir.read_dir()? {
            if entry?.file_name().to_str().is_none() {
                return Err(ApiError::new(Code::Internal, "Invalid memory filename."));
            }
        }
        Ok(store)
    }
}

impl Server for BotdMem {
    const CALLS: &'static [Call] = &Call::ALL;

    fn prime(&self, agent: &Mind, request: &PrimeRequest) -> Result<Layers, ApiError> {
        // The protocol checks the prime_with_person grant before dispatch.
        self.store().prime_with_person(agent, request)
    }

    fn remember(&self, agent: &Mind, body: RememberBody) -> Result<Uuid, ApiError> {
        self.writer(agent)?.remember(agent, body)
    }

    fn list(&self, mind: &Mind, query: &ListQuery) -> Result<Page, ApiError> {
        self.store().list(mind, query)
    }

    fn read(&self, mind: &Mind, id: Uuid) -> Result<Memory, ApiError> {
        self.store().read(mind, id)
    }

    fn edit(&self, mind: &Mind, id: Uuid, body: EditBody) -> Result<Memory, ApiError> {
        self.writer(mind)?.edit(mind, id, body)
    }

    fn pin(&self, mind: &Mind, id: Uuid, pinned: bool) -> Result<Memory, ApiError> {
        self.writer(mind)?.pin(mind, id, pinned)
    }

    fn forget(&self, mind: &Mind, id: Uuid) -> Result<(), ApiError> {
        self.writer(mind)?.forget(mind, id)
    }

    fn export(&self, mind: &Mind) -> Result<Exported, ApiError> {
        self.store().export(mind)
    }

    fn import(&self, mind: &Mind, body: ImportBody) -> Result<Imported, ApiError> {
        self.writer(mind)?.import(mind, body)
    }
}
