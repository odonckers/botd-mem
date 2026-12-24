"""Run identical out-of-corpus requests on private Rust and Blood sockets."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile
import time

from replay import exchange, policy, start

TOKEN = "ab" * 32
UID = "01938a6e-7c2b-7f3d-9e41-2a5b6c7d8e9f"
MEMORIES = "/v1/memories"


def run(server):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        policy(root, "scout", ["remember", "prime_with_person", "list", "read", "edit", "forget"], TOKEN)
        sock = start(stack, server, root)

        def call(method, path, data=None, status=200, token=TOKEN):
            body = "" if data is None else json.dumps(data, ensure_ascii=False)
            code, reply = exchange(None, sock, "scout", token, method, path, body)
            assert code == status, (server, method, path, body[:120], code, status)
            if status >= 400:
                assert reply["error"]["code"] == {400: "bad_request", 403: "forbidden", 404: "not_found"}[status]
            return reply

        def prime(event, status=400, **extra):
            return call("POST", "/v1/prime", dict(event=event, **extra), status)

        for text in ("", "x"*20001, 1, None):
            prime({"text": text})
        for kind in ("other", 2, []):
            prime({"text": "x", "kind": kind})
        for kind in ("message", "routine", "event", None):
            prime({"text": "x", "kind": kind}, 200)
        for subjects in (["bad"], [UID]*51, "bad"):
            prime({"text": "x", "subject_ids": subjects})
        prime({"text": "x"}, channel_id="bad")
        prime({"text": "x"}, standing_hash="a"*101)
        prime({"text": "x"}, standing_hash=5)
        prime({"text": "x"}, budget={"recent": -1})
        prime({"text": "x"}, budget={"standing": 1.5})
        prime({"text": "é"*20000, "subject_ids": [UID]*50}, 200,
              standing_hash="é"*100, budget={"cued": None}, channel_id=UID)
        prime({"text": "x"}, 200, budget=None)
        for kind in ("invalid", 1):
            call("POST", MEMORIES, dict(kind=kind, content="test"), 400)
        for payload in ({"n": 2**63}, {"nested": [{"n": 2**63}]}):
            call("POST", MEMORIES, dict(kind="fact", content="test", payload=payload), 400)
        assert not call("GET", MEMORIES)["memories"]
        print("priming and memory validation passed", server)

        first = call("POST", MEMORIES, dict(kind="fact", content="amber test"), 201)["id"]
        time.sleep(.025)
        second = call("POST", MEMORIES, dict(kind="fact", content="violet"), 201)["id"]

        def page(query, expected, next_cursor=None):
            answer = call("GET", MEMORIES + "?" + query)
            assert [m["id"] for m in answer["memories"]] == expected, query
            assert answer["next"] == next_cursor, answer

        for query in ("limit=50", "limit=500", "mind=scout&limit=50", "pinned=false",
                      "kind=episode&kind=fact", "cursor=0", "extra=1"):
            page(query, [second, first])
        page("limit=1", [second], "1")
        page("cursor=1&limit=1", [first])
        page("cursor=100", [])
        page("q=test&limit=50", [first])
        page("q=%61mber&limit=50", [first])
        page("q=", [])
        page("kind=trait", [])
        page("pinned=true", [])
        for query in ("limit=0", "limit=501", "limit=abc", "kind=wrong", "pinned=1", "cursor=bad"):
            call("GET", MEMORIES + "?" + query, status=400)
        print("list queries passed", server)

        for target in ("mind=person", "mind=chief", "mind=scout&mind=scout", "m%69nd=person"):
            for method, path in [("GET", MEMORIES), ("GET", MEMORIES+"/"+first),
                                 ("PATCH", MEMORIES+"/"+first), ("DELETE", MEMORIES+"/"+first),
                                 ("POST", "/v1/prime"), ("POST", MEMORIES)]:
                call(method, path+"?"+target, {}, 403)
        for method, path in (("GET", "/v1/export"), ("PUT", MEMORIES+"/"+first+"/pin"),
                             ("POST", "/v1/import"), ("DELETE", MEMORIES+"/"+first+"/pin")):
            for token in ("", TOKEN):
                call(method, path, status=403, token=token)
        call("GET", "/v1/unknown", status=404)
        call("GET", "/v1/unknown", status=403, token="")
        call("GET", MEMORIES+"/"+first+"?mind=scout")
        assert len(call("GET", MEMORIES)["memories"]) == 2
        print("authorization ordering passed", server)

        ids = {first, second}
        for i in range(49):
            saved = call("POST", MEMORIES, dict(kind="fact", content=f"item {i}"), 201)
            ids.add(saved["id"])
        initial = call("GET", MEMORIES + "?limit=50")
        assert len(initial["memories"]) == 50 and initial["next"] == "50"
        final = call("GET", MEMORIES + "?cursor=50&limit=50")
        assert len(final["memories"]) == 1 and final["next"] is None
        assert {m["id"] for m in initial["memories"] + final["memories"]} == ids
        full = call("GET", MEMORIES + "?limit=500")
        assert full["memories"] == initial["memories"] + final["memories"]
        print("multi-page listing passed", server)


for executable in sys.argv[1:]:
    run(executable)
