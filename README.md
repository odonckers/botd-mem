# botd-mem

The memory server [botd](https://github.com/odonckers/botd) uses by default. Each memory is a Markdown file you can read and edit, and botd-mem fills Priming's layers from them over botd's open memory protocol, on an owner-only Unix socket. It was called botmemd while it lived in botd.

From botd 0.3.0, botd installs and starts it for you. Any other server that speaks the memory protocol can take its place.

## Use

```sh
botd-mem serve                     # serve in the foreground
botd-mem service install           # run it as a user service (systemd or launchd)
botd-mem backup ~/memory-backup    # copy every mind and the priming log
botd-mem restore ~/memory-backup   # put them back into an empty, stopped botd-mem
botd-mem paths                     # where everything lives
```

`man botd-mem` lists every command.

## Where it keeps things

| What | Path |
| --- | --- |
| Configuration | `$XDG_CONFIG_HOME/botd-mem/config.toml` |
| Memories, one folder per mind | `$XDG_DATA_HOME/botd-mem/minds/` |
| Priming log | `$XDG_STATE_HOME/botd-mem/primings.jsonl` |
| Search index, rebuilt from the files | `$XDG_CACHE_HOME/botd-mem/index.db` |
| Socket | `$XDG_RUNTIME_DIR/botd-mem/memory.sock`, or `$XDG_STATE_HOME/botd-mem/run/` without it |

On its first start, botd-mem moves botmemd's minds and priming log from botd's folders to these, and says so. It moves nothing that is already there.

## Configuration

Every key is optional, and a key botd-mem does not know is an error. It is read at start.

```toml
[priming]
citation_weight = 50          # percent of weight each fresh citation adds to a match; 0 ranks by text alone
citation_half_life = "30d"    # how long until a citation counts half (1d to 3650d)
recent_window = "14d"         # how far back the recent layer reaches for the bot's episodes
due_window = "7d"             # how soon an intent must fall due to stand in the recent layer
search_chars = 1000           # how many characters of the event the cued layer searches with
```

## How botd-mem uses botd-memory-server

`botd-memory-server` does the protocol: it reads `Memory-Agent`, checks every body, keeps an agent to its own mind and the person's, renders and hashes the layers, and answers `GET /v1/capabilities`. botd-mem implements its `Server` trait in `src/lib.rs`, one method per call, over a store of Markdown files (`src/store.rs`) and a SQLite search index (`src/index.rs`). A memory server of your own can start the same way.

## Develop

See `AGENTS.md` for the rules and commands. Commits follow Conventional Commits.
