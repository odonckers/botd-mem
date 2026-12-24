"""Compare standing and cued layers for identical pinned facts on two sockets."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile

from replay import exchange, policy, start


def run(server):
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        root = Path(tmp)
        token = "ab" * 32
        grants = ["pin", "read", "edit", "list", "prime_with_person"]
        policy(root, "scout", grants, token)
        sock = start(stack, server, root)
        route = "/v1/memories"
        mind = root / ".local/share/botd-mem/minds/scout"
        mind.mkdir(exist_ok=True, mode=0o700)

        def call(method, path, status=200, **fields):
            code, data = exchange(None, sock, "scout", token, method, path,
                                  json.dumps(fields) if fields else "")
            assert code == status, (method, path, code, data)
            return data

        def prime(**fields):
            data = call("POST", "/v1/prime", event={"text": "orchard"}, **fields)
            del data["decision_id"]
            return data

        ids = []
        for n, text in enumerate(("orchard <gate> " * 10, "orchard path", "orchard tree"), 1):
            uid = f"{n:08x}-7c2b-7f3d-9e41-2a5b6c7d8e9f"
            ids.append(uid)
            file = mind / (uid + ".md")
            file.write_text(f'+++\nid = "{uid}"\nkind = "fact"\n'
                            f'recorded_at = 2026-01-01T00:00:0{n}.000Z\n'
                            'written_by = "agent"\nsource_type = "inferred"\npinned = false\n'
                            f'subject_ids = []\n+++\n{text}\n')
            file.chmod(0o600)
        first = route + "/" + ids[0]
        call("PUT", first + "/pin?mind=person", 403)
        call("PUT", route + "/bad/pin", 400)
        call("PUT", route + "/00000000-0000-4000-8000-000000000001/pin", 404)
        for uid in reversed(ids[:2]):
            endpoint = route + "/" + uid + "/pin"
            result = call("PUT", endpoint)
            assert result["pinned"] and result["id"] == uid
            file = mind / (uid + ".md")
            stamp = file.stat().st_mtime_ns
            assert call("PUT", endpoint) == result and file.stat().st_mtime_ns == stamp
        page = call("GET", route + "?q=orchard&pinned=true&limit=1")
        assert page["next"] == "1"
        second = call("GET", route + "?q=orchard&pinned=true&limit=1&cursor=1")
        assert {m["id"] for m in page["memories"] + second["memories"]} == set(ids[:2])
        assert second["next"] is None
        full = prime()
        assert [m["id"] for m in full["standing"]["items"]] == ids[:2]
        assert [m["id"] for m in full["cued"]["items"]] == ids[2:]
        cached = prime(standing_hash=full["standing"]["hash"])
        assert cached["standing"] == {"unchanged": True, "hash": full["standing"]["hash"]}
        assert cached["context_hash"] == full["context_hash"]
        small = prime(budget={"standing": 45})
        assert small["left_out"]["standing"] == 2 and len(small["cued"]["items"]) == 3
        assert call("PATCH", first, content="orchard revised")["pinned"]
        revised = prime(standing_hash=full["standing"]["hash"])
        assert not revised["standing"]["unchanged"]
        result = call("DELETE", first + "/pin")
        assert not result["pinned"] and result == call("DELETE", first + "/pin")
        assert call("GET", first)["content"] == "orchard revised"
        final = prime()
        stack.close()
        sock = start(stack, server, root)
        assert prime() == final
        return full, cached, small, revised, final


rust, blood = map(run, sys.argv[1:])
assert rust == blood, (rust, blood)
print("pin, filtered search, standing budget, cache and context hashes matched")
