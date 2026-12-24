"""Check newest-first listing against identical Markdown on both real servers."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile

from replay import exchange, policy, start

AGENT = "scout"
TOKEN = "ab" * 32
PATH = "/v1/memories"
# Descending instants, then descending UUID for equal instants.
STAMPS = [
    (1, "2026-01-01T00:00:00.260000001Z"),
    (2, "2026-01-01T00:00:00.26Z"),
    (5, "2026-01-01T00:00:00.200Z"),
    (4, "2026-01-01T00:00:00.2Z"),
    (3, "2026-01-01T01:00:00.200+01:00"),
    (6, "2026-01-01T00:00:00Z"),
]


def run(server, wire_stamps):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        # mkdir(parents=True) applies mode only to the leaf. Every level is private.
        mind = root
        for part in (".local", "share", "botd-mem", "minds", AGENT):
            mind = mind / part
            mind.mkdir(mode=0o700)
        records = [(f"01938a6e-7c2b-7f3d-9e41-{n:012x}", stamp) for n, stamp in STAMPS]
        ids = [uid for uid, _ in records]
        for uid, stamp in reversed(records):
            file = mind / (uid + ".md")
            file.write_text(f'+++\nid = "{uid}"\nkind = "fact"\nrecorded_at = {stamp}\n'
                            'written_by = "agent"\nsource_type = "inferred"\npinned = false\n'
                            'subject_ids = []\n+++\norchard\n')
            file.chmod(0o600)
        policy(root, AGENT, ["list", "edit"], TOKEN)
        sock = start(stack, server, root)

        def page(query, expected):
            status, body = exchange(None, sock, AGENT, TOKEN, "GET", PATH + query, "")
            assert status == 200, body
            actual = [record["id"] for record in body["memories"]]
            assert actual == expected, (server, query, actual, expected)
            return body

        original = page("", ids)
        assert [m["recorded_at"] for m in original["memories"]] == wire_stamps
        page("?q=orchard", ids)
        assert page("?limit=3", ids[:3])["next"] == "3"
        assert page("?cursor=3", ids[3:])["next"] is None
        # Editing the oldest fact changes search membership, never creation order.
        status, edited = exchange(None, sock, AGENT, TOKEN, "PATCH", PATH + "/" + ids[-1],
                                  json.dumps({"content": "quartz"}))
        assert status == 200 and edited["recorded_at"] == original["memories"][-1]["recorded_at"]
        page("", ids)
        page("?q=orchard", ids[:-1])
        page("?q=quartz", ids[-1:])
        policy(root, AGENT, [], TOKEN)
        assert exchange(None, sock, AGENT, TOKEN, "GET", PATH, "") == (
            403, {"error": {"code": "forbidden", "message": "Memory access denied."}})
        print("recorded order, ties, edit and revocation passed", server)


# Rust renders UTC milliseconds. Blood returns the original front matter spelling.
rust, blood = sys.argv[1:]
run(rust, ["2026-01-01T00:00:00.260Z"] * 2 + ["2026-01-01T00:00:00.200Z"] * 3
    + ["2026-01-01T00:00:00Z"])
run(blood, [stamp for _, stamp in STAMPS])
