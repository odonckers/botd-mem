"""Compare list pagination and cued Priming on the same facts in private homes."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile
from urllib.parse import quote

from replay import exchange, policy, start


def run(server, facts, query, budget=1500):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        mind = root
        for part in (".local", "share", "botd-mem", "minds", "scout"):
            mind = mind / part
            mind.mkdir(mode=0o700)
        for n, (second, content) in enumerate(facts, 1):
            uid = f"{n:08x}-7c2b-7f3d-9e41-2a5b6c7d8e9f"
            file = mind / (uid + ".md")
            file.write_text(f'+++\nid = "{uid}"\nkind = "fact"\n'
                            f'recorded_at = 2026-01-01T00:00:{second:02d}Z\n'
                            'written_by = "agent"\nsource_type = "inferred"\npinned = false\n'
                            f'subject_ids = []\n+++\n{content}\n')
            file.chmod(0o600)
        token = "ab" * 32
        policy(root, "scout", ["list", "prime_with_person"], token)
        sock = start(stack, server, root)

        def call(method, path, data=None):
            code, body = exchange(None, sock, "scout", token, method, path,
                                  json.dumps(data) if data else "")
            assert code == 200, (server, code, body)
            return body

        ids = []
        for offset in range(len(facts) + 1):
            page = call("GET", f"/v1/memories?q={quote(query)}&limit=1&cursor={offset}")
            ids.extend(row["id"] for row in page["memories"])
            if page["next"] is None:
                break
            assert page["next"] == str(offset + 1)
        else:
            raise AssertionError("cursor did not terminate")
        prime = call("POST", "/v1/prime", {"event": {"text": query}, "budget": {"cued": budget}})
        return ids, [item["id"] for item in prime["cued"]["items"]], prime["cued"]["text"], prime["context_hash"]


def compare(facts, query, expected, budget=1500, cued=None):
    rust, blood = (run(server, facts, query, budget) for server in sys.argv[1:])
    assert [int(uid[:8], 16) for uid in rust[0]] == expected, rust
    expected_cued = expected if cued is None else cued
    assert [int(uid[:8], 16) for uid in rust[1]] == expected_cued, rust
    assert rust == blood, (query, rust, blood)
    print("list, cued IDs, text and context hash matched", expected, budget)


pair = [(1, "orchard gate"), (2, "orchard path")]
compare(pair, "orchard gate", [1, 2])
compare(pair, "orchard gate", [1, 2], budget=40, cued=[1])
# The default Priming window ends after 1,000 characters. Listing uses all terms.
compare(pair, "orchard" + " " * 993 + "gate", [1, 2], cued=[2, 1])
compare(pair, "the", [])
compare(pair, "orchard", [2, 1])
compare([(2, "orchard"), (2, "orchard"), (1, "orchard orchard")], "orchard", [3, 2, 1])
compare([(1, "orchard"), (2, "orchard a the"), (3, "the")], "THE orchard orchard", [1, 2])
compare([(1, "gate"), (2, "orchard orchard"), (3, "orchard"), (4, "lime"), (5, "pear")],
        "orchard gate", [1, 2, 3])
