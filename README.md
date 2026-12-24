# memd

memd stores editable Markdown memories for [botd](https://github.com/odonckers/botd).
It selects context for a bot's next turn and delivers [Priming](https://botd.sh/specs/priming)
over an owner-only Unix socket.

[Install botd with `botd-mem`](https://botd.sh/install) or [build the Rust server from source](#try-it-from-source).
On Linux you can also [try the Blood preview](#blood-preview) from source.

## Current Rust server

The default memory server is the Rust executable `botd-mem`.

The repository is now named `memd`. The package, command, service and paths
still use `botd-mem` so existing installations can upgrade in place.

| Layer | Responsibility |
| --- | --- |
| [botd](https://github.com/odonckers/botd) | Request context for a bot and define the memory protocol |
| memd | Serve that protocol, enforce socket grants and manage data paths |
| [memlib](https://github.com/odonckers/memlib) | Store Markdown, maintain the search index and select priming layers |

<a id="planned-blood-service"></a>

## Blood preview

The standalone Blood server runs as `memd serve`. It checks scoped grants,
stores Markdown facts, rebuilds its search index and serves cued Priming.
It supports `remember`, `list`, `read`, `edit`, `forget` and `prime`.

Follow the [server setup and socket tests](blood/README.md) with Blood 0.0.22.
Use a fresh private home, synthetic data and a temporary token. Keep real
credentials and existing memory stores with the Rust service.

For example, save a fact and find it again with the
[memlib Blood SDK](https://github.com/odonckers/memlib/blob/main/blood/README.md).
Grant `scout` the calls `remember`, `list` and `prime_with_person` on the test socket.

```blood
let client = memlib.scoped(socket, "scout", token)?
let saved = client.remember("fact", "The orchard gate sticks.")?
let page = client.recall("orchard")?
let layers = client.prime("orchard")?
```

The recall page includes the saved ID. The cued layer includes the gate note.
Making `memd` the default is [planned](https://github.com/odonckers/botd/issues/193).

## Try it from source

The commands and configuration below apply to the Rust server.

From this checkout with Rust 1.99.1, print the paths before starting the server. This command does not start a service or migrate data.

```sh
cargo run --locked -- paths
```

To install just the Rust binary from this checkout, run
`cargo install --locked --path . --bin botd-mem`. The generated
[manual pages](man/man1/) ship in the source tree. Cargo installs only
the executable.

Check `botd status` before starting another server. If you used `botmemd`, review the [first-start migration](#where-it-keeps-things) first.

## Use

```sh
botd-mem serve                     # serve in the foreground
botd-mem service install           # register a user service (systemd or launchd)
botd-mem backup ~/memory-backup    # copy every mind and the priming log
botd-mem restore ~/memory-backup   # put them back into an empty, stopped botd-mem
botd-mem paths                     # where everything lives
```

`man botd-mem` lists every command.

## Scoped memory access

With no `BOTD_MEM_ACCESS_FILE`, `botd-mem` trusts the local account. Do not share that account with untrusted processes. Set it to the absolute path of an owner-only [access policy](https://botd.sh/specs/memory) to restrict requests by agent, credential and operation. For a bot with a stable identity, grant access to `bot-<uuid>` using its UUID. A grant for a display name cannot substitute for this identity. The server checks the policy on each request. A missing or invalid policy prevents startup before socket binding or data migration. Older builds may ignore the variable. Never unset it to recover from a startup failure.

The generic service installer cannot preserve an access policy and refuses installation while the variable is set. Configure the absolute policy path in the service environment for every start. Verify an unauthenticated data request fails and an explicitly authorized request succeeds, including after restart. A capabilities response alone cannot confirm enforcement.

## Where it keeps things

| What | Path |
| --- | --- |
| Configuration | `$XDG_CONFIG_HOME/botd-mem/config.toml` |
| Memories, one folder per mind | `$XDG_DATA_HOME/botd-mem/minds/` |
| Priming log | `$XDG_STATE_HOME/botd-mem/primings.jsonl` |
| Search index, rebuilt from the files | `$XDG_CACHE_HOME/botd-mem/index.db` |
| Socket | `$XDG_RUNTIME_DIR/botd-mem/memory.sock`, or `$XDG_STATE_HOME/botd-mem/run/memory.sock` without it |

On first start, `botd-mem` moves the former `botmemd` minds and priming log from botd’s folders and reports the move. It skips each destination that already exists.

Keep each mind and its `forgotten/` archive in real directories. The server refuses symbolic links for these directories and skips symbolic links and files with multiple hard links when indexing memories. Backup and restore stop on linked or special files in the minds tree or at the priming log. Restore accepts empty mind directories and creates files with owner-only permissions. If the backup includes a priming log, move any existing log aside first. A failed copy can leave a partial destination. Keep the data tree private and stable during use, since these checks cannot prevent a local writer from swapping paths during a call.

Keep only one active Markdown file per memory id within a mind. With duplicate ids, one copy is indexed and the others are skipped. Edits apply to the indexed copy only. A cache rebuild can select another copy. Forgetting an ambiguous id returns `409 conflict` without moving any file. Stop concurrent writers, compare the copies and move the unwanted copies out of the active folder before retrying. Forgetting moves the remaining file to `forgotten/`. It does not erase backups or the priming log.

The search cache checks inode, size, modification time and Unix status change time. This catches in-place corrections that preserve the modification time when the filesystem records a distinct status change. The cache rebuilds once on upgrade. On coarse timestamp filesystems prefer atomic file replacement.

## Configuration

Every key is optional, and a key botd-mem does not know is an error. It is read at start.

```toml
[priming]
citation_weight = 50          # percent of weight each fresh citation adds to a match. 0 ranks by text alone
citation_half_life = "30d"    # how long until a citation counts half (1d to 3650d)
recent_window = "14d"         # how far back the recent layer reaches for the bot's episodes
due_window = "7d"             # how soon an intent must fall due to stand in the recent layer
search_chars = 1000           # how many characters of the event the cued layer searches with
```

## Compatibility

botd connects through the [memory protocol](https://botd.sh/specs/memory). The published `botd-memory-server` 0.2.0 lacks scoped sockets. This checkout pins a compatible Git revision in [Cargo.toml](./Cargo.toml). [CI](./.github/workflows/ci.yml) runs [`botd memory check`](https://botd.sh/commands#botd-memory-check) from that same revision against a disposable unscoped socket. The scoped tests exercise grants and revocation separately.

## How memory requests work

`botd-memory-server` validates each request and checks access before dispatch.
The adapter in [src/lib.rs](./src/lib.rs) implements its `Server` trait. For
priming, the protocol checks `prime_with_person` before the adapter includes
the person's memories. The embedded store runs in the same process.
See [Write a memory server](https://botd.sh/protocols/memory-server) to implement the same interface.

<a id="develop"></a>

## Contributing

See [AGENTS.md](./AGENTS.md) for the development workflow and checks. Commits follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/).

## License

[MIT](./LICENSE).
