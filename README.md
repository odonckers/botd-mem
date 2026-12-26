# memd

For the [source installation](https://botd.sh/install#install-the-memory-server),
run `botd-mem paths` to find your memory files and Unix socket.
It prints five paths without starting the service or moving files.
The bundled release starts memory with `botmemd`. The commands below
apply to the [source executable](#try-it-from-source).

<a id="current-rust-server"></a>

## Source installation

`botd-mem` serves memory for source installations of botd. It stores editable
Markdown and selects context for a bot's next turn. The executable
uses the [memlib store](https://github.com/odonckers/memlib/blob/main/docs/store.md).
Clients use the open [memory protocol](https://botd.sh/specs/memory)
and [Priming](https://botd.sh/specs/priming) over an owner-only socket.

[Start or stop](#use) · [Restrict access](#scoped-memory-access) ·
[Find files](#where-it-keeps-things) · [Tune Priming](#configuration) ·
[Back up and restore](#back-up-and-restore)

<a id="planned-blood-service"></a>

## Blood preview

On Linux, [try the standalone preview](blood/README.md) with a disposable
home and synthetic facts. Its commands are `memd paths` and `memd serve`.
Keep existing stores and credentials with the installed service.

## Try it from source

From the repository root with the [pinned toolchain](rust-toolchain.toml),
print the same five paths with `cargo run --locked -- paths`.
To install the executable alone, run
`cargo install --locked --path . --bin botd-mem`.
The [manual pages](man/man1/) are separate.

## Use

Check for an existing server with `botd status` if botd is installed.
Review [first-start moves](#where-it-keeps-things) and
[access](#scoped-memory-access) before starting.

- Run `botd-mem serve` in the foreground. Look for `serving on` and the
  socket path. Stop with Ctrl-C or SIGTERM. Exit 4 means another server
  is listening. Check its path before retrying.
- For a trusted, unscoped account, `botd-mem service install` writes a
  systemd user unit on Linux or a launchd agent on macOS. It removes an
  existing `botmemd` service file. Confirm the previous server has exited
  before running the printed start command.
- `botd-mem service uninstall` asks the service manager to stop the
  service and removes its file even if the stop request fails. With no
  file it succeeds without requesting a stop. A foreground server can
  keep running.

Before [backup or restore](#back-up-and-restore), confirm the server
process has exited and the socket shown by `botd-mem paths` no longer
accepts connections. If it still responds, stop the process through its
manager or foreground terminal and check again. Exit 0 from uninstall
alone does not confirm shutdown.

## Scoped memory access

Without `BOTD_MEM_ACCESS_FILE`, the source server trusts the local
account. Keep untrusted processes off that account. To restrict access,
set this variable to the absolute path of an owner-only
[access policy](https://botd.sh/specs/memory) in the environment of
every start. The generic service installer refuses this setting because
it cannot preserve it. Configure your service manager explicitly.

Grant only the required calls. For a stable bot identity use
`bot-<uuid>` with the bot's UUID, never its display name. The server checks
the policy on each request. A missing or invalid configured policy blocks
startup before migration or binding. Fix the path, permissions or policy
and restart with the variable intact.

After every restart verify that an unauthenticated data request fails and
an authorized one succeeds. Discovery alone proves nothing about grants.
Older builds may ignore the setting. Stop the server if enforcement fails.

## Where it keeps things

`botd-mem paths` uses absolute XDG overrides. Empty, relative or missing
values use the defaults below.

| Output | Base variable | Default path |
| --- | --- | --- |
| `config` | `XDG_CONFIG_HOME` | `~/.config/botd-mem/config.toml` |
| `minds` | `XDG_DATA_HOME` | `~/.local/share/botd-mem/minds/` |
| `log` | `XDG_STATE_HOME` | `~/.local/state/botd-mem/primings.jsonl` |
| `index` | `XDG_CACHE_HOME` | `~/.cache/botd-mem/index.db` |
| `socket` | `XDG_RUNTIME_DIR` | Under the state base at `botd-mem/run/memory.sock` |

With an absolute runtime directory the socket is
`$XDG_RUNTIME_DIR/botd-mem/memory.sock`. First start moves the former
`botmemd` minds and log from botd's directories, reporting each move
and skipping each existing destination.

Keep each mind and its `forgotten/` archive in real, private directories.
Indexing skips symlinks and multiply linked files. The index rebuilds
from Markdown. It checks inode, size, modification and status change
times. Prefer atomic replacement on filesystems with coarse timestamps.

### Resolve duplicate IDs

One active copy per ID gets indexed in a mind. An edit affects only that
copy and a rebuild can choose another. Forget returns `409 conflict`
without moving either file. Stop writers, compare copies and move extra
copies outside the mind before retrying. Forget moves the remaining file
to `forgotten/`. Backups and the priming log retain their history.

## Back up and restore

1. Stop the service and other writers. Keep paths private and stable
   throughout the copy. Link checks cannot prevent a concurrent path swap.
2. Run `botd-mem backup "$HOME/memory-backup"` with a new destination.
   Check for `backed up to`, then verify the copy contains `minds/` and
   the priming log if present. Restore requires a `minds/` directory.
   Save configuration and policy separately. The index is disposable.
3. On the stopped destination check `botd-mem paths`. Move existing
   memories and any log safely aside. Empty mind directories are fine.
   Run `botd-mem restore "$HOME/memory-backup"`. Look for `restored from`,
   then restart with the same access controls and read a known ID.

Both commands reject links and special files in the minds tree or at
the log. Restore writes owner-only files. After a failed copy preserve
the original, set the partial destination aside and retry into a fresh
destination.

## Configuration

Edit the `config` path and restart. All keys are optional. A missing file
uses these defaults. For exit 3 correct the reported setting, including
any unknown key, before restarting.

```toml
[priming]
citation_weight = 50        # percent per fresh citation, 0–100 (0 uses text alone)
citation_half_life = "30d"  # time until a citation counts half
recent_window = "14d"       # how far back to include the bot's episodes
due_window = "7d"           # how soon an intent must fall due for the recent layer
search_chars = 1000         # event characters used for cued search, 0–65535
```

Use a whole number followed by `d`, `h`, `m` or `s`. Durations run up to
3650 days. The minimum is one day for half-life and one hour for either window.

## Compatibility

[Cargo.toml](Cargo.toml) pins a scoped-socket implementation of
`botd-memory-server`. [CI](.github/workflows/ci.yml) runs
[`botd memory check`](https://botd.sh/commands#botd-memory-check) from
the same revision on a disposable unscoped socket. Separate tests cover
grants and revocation.

## How memory requests work

`botd-memory-server` validates requests and checks access before dispatch
to the [adapter](src/lib.rs). Including a person's memories requires
`prime_with_person`. The store runs in the same process.
See [Write a memory server](https://botd.sh/protocols/memory-server).

<a id="develop"></a>

## Contributing

See [AGENTS.md](AGENTS.md) for checks and conventions.

## License

[MIT](LICENSE)
