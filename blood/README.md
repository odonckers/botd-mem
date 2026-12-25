# Disposable Blood memory service

This preview serves a scoped subset of [memory 0.1 and Priming 0.6-draft](https://github.com/odonckers/botd/blob/c23ababb479aecbd4fc5ec76bec06b9ac4e40392/docs/specs/memory.md)
on Linux. Only use synthetic data, temporary grants and fresh private homes.
Keep the existing Rust service and production paths unchanged.

## Reproduce

From this directory with Blood 0.0.22, Clang, Python 3.11+ and Rust 1.99.1:

```sh
(cd .. && cargo test --locked && cargo build --locked)
blood check
blood test --engine vm
bash verify.sh ../target/debug/botd-mem
```

The script verifies the pinned exchanges.json digest, builds memd and creates
a temporary botd-mem symlink. It runs the same 24 exchanges against separate
Rust and Blood sockets. The first request compares discovery explicitly. Blood
identifies itself as memd. The calls list must match the fixture exactly.
The remaining 23 responses must match the reference after binding UUIDs and
timestamps by record and field, checking decision IDs and recomputing refs,
token counts and context hashes. The replay uses a separate pair of private
homes for each run. Keep Python assertions enabled.

To check ordering separately after building the Rust server, run

```sh
work=$(mktemp -d)
blood build -o "$work/memd"
python3 -B order_test.py ../target/debug/botd-mem "$work/memd"
python3 -B ranking_test.py ../target/debug/botd-mem "$work/memd"
```

Both tests use identical Markdown facts on the two sockets.
Both sort at nanosecond precision and render UTC milliseconds on the wire.
Blood keeps the original timestamp spelling when editing Markdown.
`order_test.py` checks offsets, fractional seconds and ties.
`ranking_test.py` compares one-result pages, cued IDs, rendered text and
context hashes. It covers an older "orchard gate" and a newer "orchard path"
for the query "orchard gate", including a budget that fits only one fact.

The script also runs protocol_test.py against both servers for input validation,
scoped grants and pagination across 51 records. framing_test.py sends raw bytes
to Blood. A bare LF after Memory-Agent yields 400 before authorization in
Blood. The pinned Rust listener rejects this case with 403.

To repeat through the standalone SDK, build a pinned client outside this tree:

```sh
work=$(mktemp -d)
rev=15eea5d7e0e118b1c6e65a66495ed8d8cc629109
git clone https://github.com/odonckers/memlib.git "$work/sdk"
git -C "$work/sdk" checkout --detach "$rev"
(cd "$work/sdk" && blood build example.main -o "$work/client")
MEMLIB_CLIENT="$work/client" bash verify.sh ../target/debug/botd-mem
```

## Interface

Build with `blood build -o "$work/memd"`. Run `"$work/memd" serve` with
HOME, MEMD_TEST_HOME and XDG_RUNTIME_DIR set to the same absolute, newly
created 0700 directory. BOTD_MEM_ACCESS_FILE must point at an absolute,
single-link 0600 scoped policy. See replay.py for disposable setup. The service
checks the kernel peer UID before reading, authenticates before collecting the body and rechecks each grant after
receiving its body. Replacing the policy can revoke access during a request.
Only discovery is anonymous. Use a new connection for each request.
Header lines require CRLF. Bare CR, LF and other disallowed controls fail
with 400 before authorization. Only spaces and horizontal tabs are stripped.

The socket is `$XDG_RUNTIME_DIR/botd-mem/memory.sock`. The data root is
`$HOME/.local/share/botd-mem/minds`. Use `memd paths` to print
the five tab-separated layout entries without creating files. It follows
absolute XDG overrides and falls back to the state directory for the socket
when XDG_RUNTIME_DIR is unset or relative. The disposable `serve` command
still requires the private home and runtime settings above. It uses the
default data directory. Keep XDG_DATA_HOME unset in this test environment.
The executable alias in verify.sh supports paths and serve only.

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

Run `python3 -B citation_test.py ../target/debug/botd-mem "$work/memd"`
to verify the reference service can resolve these citations after restart.
Recording episodes and applying their weights still require that service.

## Search and cued Priming

For a single mind of facts, [ranking.blood](ranking.blood) follows
[pinned memlib](https://github.com/odonckers/memlib/tree/98afd67c13789e12dc063c4d248c9a732b49e7fe/src).
It uses `priming.rs` query rules and `stopwords.txt`. Listing uses the entire
query. Priming uses the first 1,000 event characters, the Rust default.
Any distinct lowercase alphanumeric term of three or more characters can
match after stopword removal.

Rust calls SQLite FTS5 `bm25(fts, 1.0)` in `index.rs`. Blood computes the
positive relevance used by `store.rs` and `priming.rs` with the formula in
`fts5Bm25GetData` and `fts5Bm25Function` from the SQLite source bundled
with `libsqlite3-sys` 0.39.1.
It counts repeated terms and all document tokens, including short words.
The constants are `k1 = 1.2` and `b = 0.75`. Nonpositive inverse document
frequency becomes `0.000001`.

The differential cases cover ASCII words and one active mind. Blood uses
its own Unicode classification and lowercase mapping. SQLite uses
`unicode61 remove_diacritics 0`. Unicode edge cases and near-equal floating
point scores remain unqualified. Blood computes statistics only over this
mind. A Rust index containing other minds can give different scores.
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

Run `python3 -B transfer_test.py ../target/debug/botd-mem "$work/memd"`
to check both directions, including exact Markdown, refusals, conflicts,
stable IDs, repeated imports, damaged destinations and symlinks.

## Damaged Markdown

List, search and Priming omit records that cannot decode as UTF-8 or parse
as canonical facts. A direct GET for an omitted ID returns 404. This includes
valid formats outside the supported subset, so a missing result cannot prove
that a file is absent. A repaired canonical file returns on the next query.
Unsafe file modes, links and I/O errors still fail the scan. Pin changes, PATCH and DELETE
check the original files independently and refuse unverifiable mutations.

Run `python3 -B damage_test.py "$work/memd" ../target/debug/botd-mem` to
check live damage, repair, restart and Rust reattachment on malformed TOML.

## Resolve a duplicate ID before editing or forgetting

After authorization, pin changes, PATCH and DELETE check the target mind's active Markdown
files. The server checks the ID in each file's front matter, including files
with a different basename or an uppercase extension. Hidden files, the
`forgotten/` archive and other minds are outside this check.

- DELETE returns `409 conflict` when two active facts declare the target ID.
  This matches the [memory protocol](https://github.com/odonckers/botd/blob/c23ababb479aecbd4fc5ec76bec06b9ac4e40392/docs/specs/memory.md).
- PATCH and pin changes return `501 unsupported` for an ambiguous edit. Rust edits its
  indexed copy. The preview has no persistent choice between copies.
- If an unreadable, unsafe or unsupported file prevents verification,
  the preview refuses the mutation with `500 internal`. This can block
  changes to an unrelated record in the same mind.

These refusals leave the files in place. Stop writers, compare the copies
and move the unwanted copies outside the mind. Keep the remaining canonical
fact at `<id>.md` and retry. The scan adds work proportional to the files
in the mind. It cannot prevent a concurrent filesystem change.

From this directory, build both servers as above and run
`python3 -B duplicate_test.py ../target/debug/botd-mem "$work/memd"`.
The test restores a synthetic backup into separate private homes, checks
both files byte for byte and reattaches Rust after a successful forget.

## Qualification and rollback

1. Keep trusted Rust credential handling until policy races, malformed traffic,
   deadlines, denial of service and the unaudited Blood crypto are reviewed.
2. Keep Rust for general stores until arbitrary TOML, metadata, linked paths,
   duplicate IDs, multi-mind ranking, all memory kinds and Priming logs
   pass differential checks. Never start this preview on a production store.
3. Backup and restore still require Rust. recovery.py interrupts a real write
   with a file size limit, checks restart through the alias, runs the Rust
   backup and restore commands, then compares IDs, Markdown bytes, recall and
   Priming hashes. Native backup, restore and migration remain unqualified.
4. Keep botd on its current client pending an independent integration run
   with the pinned SDK, scoped credentials, restart and rollback. This harness
   uses no botd process.

Stop the preview first. To reattach Rust in the original disposable environment
with the same HOME, XDG_RUNTIME_DIR and BOTD_MEM_ACCESS_FILE, run
`../target/debug/botd-mem serve`. For an offline copy use
`../target/debug/botd-mem backup "$work/backup"` while stopped, then
`HOME="$(mktemp -d)" ../target/debug/botd-mem restore "$work/backup"`.
Never remove the policy to recover access.
