<a id="disposable-blood-memory-service"></a>

# Try the Blood memory service

On Linux, [save and read a fact with the Unix client](https://github.com/odonckers/memlib/blob/main/blood/README.md#install-in-a-clean-project).
The client checks that a denied delete leaves the fact readable.
Use only synthetic data, temporary grants and a fresh private home.

This preview implements a subset of [memory](https://botd.sh/specs/memory)
and [Priming](https://botd.sh/specs/priming). For persistent data see
[the source service](../README.md#use).

## Inspect paths

From this directory with Blood 0.0.22 and Clang, build the executable
and inspect a temporary home without opening a socket.

```sh
work=$(mktemp -d)
blood build -o "$work/memd"
env -i HOME="$work" "$work/memd" paths
```

Expect five tab-separated entries ending with the socket at
`$work/.local/state/botd-mem/run/memory.sock`. Like
[`botd-mem paths`](../README.md#where-it-keeps-things), this command
resolves absolute XDG overrides. Relative values use the defaults.
Printing a path does not mean the preview uses that file.

## Interface

For `memd serve`, set `HOME`, `MEMD_TEST_HOME` and `XDG_RUNTIME_DIR`
to the same absolute, new 0700 directory. Set `BOTD_MEM_ACCESS_FILE`
to an absolute path to a single-link 0600 policy. Leave other XDG
overrides unset. See [the disposable launcher](replay.py).
The socket is `$XDG_RUNTIME_DIR/botd-mem/memory.sock`. Facts live in
`$HOME/.local/share/botd-mem/minds`. The preview has no service installer,
persistent index or configurable Priming settings.

The server checks peer UID before reading and grants before collecting
the body and again at dispatch. Only discovery is anonymous. Use a new
connection per request. Bare CR or LF and other disallowed controls in
headers fail with 400 before authorization.

- POST /v1/memories creates an inferred, agent-written fact with a UUIDv7.
  GET and PATCH /v1/memories/{id} read and replace its content. DELETE moves
  it to forgotten/. The writer syncs the staged file and parent directory.
  Invalid kinds and out-of-range payload integers return 400. Valid non-fact
  kinds and payload objects return 501. Only canonical fact front matter
  is editable. Other formats fail closed.
- PUT and DELETE /v1/memories/{id}/pin set and clear a fact's pin. Both
  require the pin grant. Repeating the operation leaves the file unchanged.
  Use pinned=true to select pins before pagination.
- GET /v1/memories accepts q, repeated kind, pinned, limit (1–500, default 50)
  and cursor. Use the returned next string as the next cursor. The index rebuilds from
  active Markdown on each query. With no `q`, results sort by the instant in
  `recorded_at`, newest first, then by descending UUID. Search ranks matches
  by BM25 before pagination and uses the same order for ties. Edits keep the
  original recording time. A single mind parameter may name only the
  authenticated agent.
- POST /v1/prime requires 1 to 20,000 characters of event text. Optional
  kind must be message, routine or event. The server validates channel and
  subject UUIDs, layer budgets and standing_hash (up to 100 characters).
  Channel and subject metadata do not rank these facts. Pinned facts fill standing oldest
  first until one exceeds the budget. Matching facts outside that selection
  compete for cued space. A matching standing_hash suppresses standing text
  and items while keeping the full context hash. The service uses the legacy
  botmemd.one-reader.v1 identifier. No person data, standing traits, episodes,
  intents or cross-turn weighting are implemented.
- The server handles one connection at a time. It allows 16 KiB of headers
  and 1 MiB of request body. One three-second deadline covers receiving both.
  A separate three-second deadline covers sending the response. A timeout
  closes the connection. If a reply is incomplete, check the store before
  retrying a write. The server may already have committed it. These deadlines
  do not bound store work or prevent a queue of stalled connections.
  Keep the filesystem private and stable during use.

## Priming decision log

A successful prime appends and syncs one JSON line in
`$HOME/.local/state/botd-mem/primings.jsonl`. Each line records the decision
ID, agent, UTC time, context hash and ordered layer, ID and ref for each
selected memory. Cached standing items still count. The log contains no
event text, memory content or bearer token. Treat its IDs as private.

The file must be a single-link regular file owned by the service account
with mode 0600. If the server cannot append and sync the decision, Priming
fails. A failed response does not guarantee that no bytes were written.
If the last line lacks a newline, the next append preserves those bytes
and inserts a newline before the new decision. Both are synced before success.
Retain the log with its store. There is no automatic rotation.

## Search and cued Priming

For a single mind of facts, [ranking.blood](ranking.blood) follows
[pinned memlib](https://github.com/odonckers/memlib/tree/98afd67c13789e12dc063c4d248c9a732b49e7fe/src).
It uses `priming.rs` query rules and `stopwords.txt`. Listing uses the entire
query. Priming uses the first 1,000 event characters, the default search window.
Any distinct lowercase alphanumeric term of three or more characters can
match after stopword removal.

The reference store uses SQLite FTS5 BM25. The tests cover ASCII
words and one active mind. Blood uses
its own Unicode classification and lowercase mapping. SQLite uses
`unicode61 remove_diacritics 0`. Unicode edge cases and near-equal floating
point scores remain unqualified. Blood computes statistics only over this
mind. An index containing other minds can give different scores.
Custom search windows, citation weights and person or subject ranking
remain outside the preview. No scores are stored in Markdown or sent
over the socket.

## Scoped file transfer

GET /v1/export returns a `files` array of `path` and `content` strings in
filename order for the authenticated mind. Export uses the same supported
active records as listing. It omits damaged and unsupported records and
the forgotten archive. Keep separate backups of the original files.

POST /v1/import takes the same body. Grant import only to trusted writers.
Relative Markdown paths identify the input. The server writes only to the
canonical filename for the UUID. It accepts the exact Markdown it exports
and a minimal LF-delimited fact with only `kind = "fact"` between `+++` lines.
For that minimal form it derives UUIDv5 from the URL namespace and
`botmemd:import/<mind>/<path>`. As in memlib, the default author is person
and the source is user_stated. Repeating the import preserves recording time.

Invalid paths and unsupported formats appear in `refused`. A duplicate ID
in the accepted set returns 409 before writes. Unverifiable active files
block writes with 500. Each replacement is synced separately, so a later
I/O failure can leave earlier writes in place. The 1 MiB request limit
applies to the whole JSON body. Split larger exports before importing.

## Damaged Markdown

List, search and Priming omit records that cannot decode as UTF-8 or parse
as canonical facts. A direct GET for an omitted ID returns 404. This includes
valid formats outside the supported subset, so a missing result cannot prove
that a file is absent. A repaired canonical file returns on the next query.
Unsafe file modes, links and I/O errors still fail the scan. Pin changes, PATCH and DELETE
check the original files independently and refuse unverifiable mutations.

## Resolve a duplicate ID before editing or forgetting

After authorization, pin changes, PATCH and DELETE check the target mind's active Markdown
files. The server checks the ID in each file's front matter, including files
with a different basename or an uppercase extension. Hidden files, the
`forgotten/` archive and other minds are outside this check.

- DELETE returns `409 conflict` when two active facts declare the target ID.
- PATCH and pin changes return `501 unsupported` for an ambiguous edit. The source service edits its
  indexed copy. The preview has no persistent choice between copies.
- If an unreadable, unsafe or unsupported file prevents verification,
  the preview refuses the mutation with `500 internal`. This can block
  changes to an unrelated record in the same mind.

These refusals leave the files in place. Stop writers, compare the copies
and move the unwanted copies outside the mind. Keep the remaining canonical
fact at `<id>.md` and retry. The scan adds work proportional to the files
in the mind. It cannot prevent a concurrent filesystem change.

## Qualification and rollback

Keep real credentials and stores away from this preview. Security review,
general Markdown support and botd integration remain unverified. For a
disposable store stop the preview before starting the source
`botd-mem serve` with the same private home, runtime and policy.
Check a known ID. Never remove the policy to recover access.
Use [source backup and restore](../README.md#back-up-and-restore) offline.
The preview has no backup, restore or migration command.

## Reproduce

From this directory with the tools above, curl, Python 3.11+ with
assertions enabled and the [pinned Rust toolchain](../rust-toolchain.toml),
run the socket checks against both implementations.

```sh
(cd .. && cargo test --locked && cargo build --locked)
blood check
blood test --engine vm
bash verify.sh ../target/debug/botd-mem
```

[verify.sh](verify.sh) checks the fixture digest and replays 24 exchanges
on separate private sockets. It compares advertised calls, binds generated
IDs and timestamps and checks refs, counts and hashes. A bare LF after
`Memory-Agent` returns 400 here and 403 on the reference listener.

The suite covers path discovery, scoped access, deadlines, pagination,
ordering, ranking, pins, transfers, damaged files and citations.
[recovery.py](recovery.py) interrupts a write, restarts via a temporary
executable alias, backs up and restores with `botd-mem`, then compares
Markdown, IDs, recall and context hashes. No botd process runs.

For additional replay through the SDK set `MEMLIB_CLIENT` to the absolute
path of the built [example client](https://github.com/odonckers/memlib/blob/main/blood/README.md#install-in-a-clean-project)
when running `verify.sh`.
