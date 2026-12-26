"""Check a damaged active record through real sockets and a Rust reattachment."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile

from replay import exchange, policy, start


def check(blood, rust=None):
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        token = "ab" * 32
        policy(home, "scout", ["remember", "read", "edit", "forget", "pin", "list", "prime_with_person"], token)
        mind = home / ".local/share/botd-mem/minds/scout"
        route = "/v1/memories"

        def call(method, path, expected=200, **fields):
            code, data = exchange(None, sock, "scout", token, method, path,
                                  json.dumps(fields) if fields else "")
            assert code == expected, (method, path, code, data)
            return data

        def recall():
            for query in ("?limit=1", "?q=orchard&limit=1"):
                page = call("GET", route + query)
                assert [m["id"] for m in page["memories"]] == [good] and page["next"] is None
            assert not call("GET", route + "?q=spoiled")["memories"]
            prime = call("POST", "/v1/prime", event={"text": "orchard spoiled"})
            assert [i["id"] for i in prime["cued"]["items"]] == [good]
            assert call("GET", route + "/" + good)["content"] == "orchard gate"
            return prime["cued"]["text"], prime["context_hash"]

        def snapshot():
            return {p.relative_to(mind): p.read_bytes() for p in mind.rglob("*") if p.is_file()}

        with ExitStack() as stack:
            sock = start(stack, blood, home)
            good = call("POST", route, 201, kind="fact", content="orchard gate")["id"]
            baseline = recall()
            bad = call("POST", route, 201, kind="fact", content="orchard spoiled")["id"]
            path = mind / (bad + ".md")
            original = path.read_bytes()
            assert len(call("GET", route)["memories"]) == 2
            for damaged in (b"\xff", original.replace(b"recorded_at = ", b"recorded_at = invalid"),
                            b"+++\nid = [\n+++\norchard spoiled\n"):
                path.write_bytes(damaged)
                before = snapshot()
                assert recall() == baseline
                assert call("GET", route + "/" + bad, 404)["error"]["code"] == "not_found"
                for uid in (bad, good):
                    for method in ("PUT", "DELETE"):
                        assert call(method, route + "/" + uid + "/pin", 500)["error"]["code"] == "internal"
                        assert snapshot() == before
                    for method, body in (("PATCH", {"content": "changed"}), ("DELETE", {})):
                        assert call(method, route + "/" + uid, 500, **body)["error"]["code"] == "internal"
                        assert snapshot() == before
                path.write_bytes(original)
                assert call("GET", route + "?q=spoiled")["memories"][0]["id"] == bad
            header = (f'+++\nkind = "fact"\nid = "{bad}"\n'
                      'recorded_at = 2026-01-01T00:00:00Z\n')
            for pin, method in (("", "PUT"), ("pinned = true\n", "DELETE")):
                prefix = (header + pin + "+++\n").encode()
                full = prefix + b"x" * (1048575 - len(prefix)) + b"\n"
                path.write_bytes(full)
                assert call(method, route + "/" + bad + "/pin", 500)["error"]["code"] == "internal"
                assert path.read_bytes() == full, path.stat().st_size
                row = call("GET", route + "/" + bad)
                assert row in call("GET", route)["memories"]
            path.write_bytes(full[:-2] + b"\n")
            assert not call("DELETE", route + "/" + bad + "/pin")["pinned"]
            assert path.stat().st_size == 1048576
            path.chmod(0o644)
            assert call("GET", route, 500)["error"]["code"] == "internal"
            assert call("POST", "/v1/prime", 500, event={"text": "orchard"})["error"]["code"] == "internal"
            path.chmod(0o600)
            path.write_bytes(damaged)
        before = snapshot()
        for server in ([blood, rust] if rust else [blood]):
            with ExitStack() as stack:
                sock = start(stack, server, home)
                assert recall() == baseline
                assert call("GET", route + "/" + bad, 404)["error"]["code"] == "not_found"
            assert snapshot() == before
            print("healthy recall, missing damaged ID and unchanged files after restart", server)


check(*sys.argv[1:])
