//! Where botd-mem keeps everything: its own XDG directories, under the
//! name `botd-mem`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// Every path botd-mem reads or writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// `config.toml`.
    pub config: PathBuf,
    /// One folder per mind.
    pub minds: PathBuf,
    /// `primings.jsonl`.
    pub log: PathBuf,
    /// `index.db`, the search index, rebuilt from the minds when missing.
    pub index: PathBuf,
    pub socket: PathBuf,
    /// Where botmemd kept the minds and the log, under botd's directories,
    /// for the one move to the paths above.
    old_minds: PathBuf,
    old_log: PathBuf,
}

const NAME: &str = "botd-mem";

impl Layout {
    /// The layout under `home`, with each `XDG_*` variable `var` gives. A
    /// variable that is unset, empty or relative is ignored, as the XDG Base
    /// Directory specification asks.
    pub fn resolve(home: &Path, var: impl Fn(&str) -> Option<OsString>) -> Self {
        let base = |name: &str, default: &str| {
            var(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(default))
        };
        let config = base("XDG_CONFIG_HOME", ".config");
        let data = base("XDG_DATA_HOME", ".local/share");
        let state = base("XDG_STATE_HOME", ".local/state");
        let cache = base("XDG_CACHE_HOME", ".cache");
        let runtime = var("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map_or_else(|| state.join(NAME).join("run"), |p| p.join(NAME));
        Self {
            config: config.join(NAME).join("config.toml"),
            minds: data.join(NAME).join("minds"),
            log: state.join(NAME).join("primings.jsonl"),
            index: cache.join(NAME).join("index.db"),
            socket: runtime.join("memory.sock"),
            old_minds: data.join("botd/memory/minds"),
            old_log: state.join("botd/memory/primings.jsonl"),
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
        Ok(Self::resolve(Path::new(&home), |name| {
            std::env::var_os(name)
        }))
    }

    /// Moves botmemd's minds and log to botd-mem's paths, each only when
    /// the old one exists and the new one does not, so a second run moves
    /// nothing. Returns each move made, as `(from, to)`.
    pub fn move_from_botmemd(&self) -> io::Result<Vec<(PathBuf, PathBuf)>> {
        let mut moved = Vec::new();
        for (from, to) in [(&self.old_minds, &self.minds), (&self.old_log, &self.log)] {
            if from.exists() && !to.exists() {
                if let Some(parent) = to.parent() {
                    crate::private_dir(parent)?;
                }
                std::fs::rename(from, to)?;
                moved.push((from.clone(), to.clone()));
            }
        }
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn botmemds_files_move_once() {
        let home = tempfile::tempdir().unwrap();
        let layout = Layout::resolve(home.path(), |_| None);
        let old = home.path().join(".local/share/botd/memory/minds/person");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a.md"), "x").unwrap();
        let log = home.path().join(".local/state/botd/memory/primings.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(&log, "{}\n").unwrap();

        assert_eq!(layout.move_from_botmemd().unwrap().len(), 2);
        assert!(layout.minds.join("person/a.md").is_file());
        assert!(layout.log.is_file());
        assert_eq!(layout.move_from_botmemd().unwrap(), Vec::new());
    }

    #[test]
    fn the_socket_falls_back_to_the_state_directory() {
        let home = Path::new("/home/a");
        let without = Layout::resolve(home, |_| None);
        assert_eq!(
            without.socket,
            Path::new("/home/a/.local/state/botd-mem/run/memory.sock")
        );
        let with = Layout::resolve(home, |name| {
            (name == "XDG_RUNTIME_DIR").then(|| "/run/user/1".into())
        });
        assert_eq!(with.socket, Path::new("/run/user/1/botd-mem/memory.sock"));
    }
}
