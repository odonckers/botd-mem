"""Resolve a Blood decision through the reference service after a restart."""
from contextlib import ExitStack
from datetime import datetime
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from replay import exchange, policy, start

rust, blood = sys.argv[1:]


def run(server):
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        home = Path(tmp)
        token = "ab" * 32
        grants = ["remember", "prime_with_person", "pin"]
        policy(home, "scout", grants, token)
        sock = start(stack, server, home)
        log = home / ".local/state/botd-mem/primings.jsonl"
        route = "/v1/memories"

        def call(path, status=200, method="POST", **fields):
            code, data = exchange(None, sock, "scout", token, method, path,
                                  json.dumps(fields) if fields else "")
            assert code == status, (code, data)
            return data

        def fact(text):
            return call(route, 201, kind="fact", content=text)["id"]

        pinned = fact("private standing fact")
        call(route + "/" + pinned + "/pin", method="PUT")
        older = fact("orchard gate alpha")
        time.sleep(.01)
        newer = fact("orchard gate bravo")
        event = {"text": "orchard private-event"}
        first = call("/v1/prime", event=event)
        assert [i["id"] for i in first["cued"]["items"]] == [newer, older]
        cached = call("/v1/prime", event=event, standing_hash=first["standing"]["hash"])
        assert cached["standing"]["unchanged"]
        assert log.is_file(), "missing decision log"
        assert log.stat().st_mode == 0o100600
        text = log.read_text()
        assert "private" not in text and "orchard" not in text and token not in text
        rows = [json.loads(line) for line in text.splitlines()]
        expected = [dict(layer=layer, id=i["id"], ref=i["ref"])
                    for layer in ("standing", "cued") for i in first[layer]["items"]]
        for row, prime in zip(rows, [first, cached], strict=True):
            assert datetime.fromisoformat(row.pop("at")).utcoffset().total_seconds() == 0
            assert row == dict(decision_id=prime["decision_id"], agent="scout",
                               context_hash=prime["context_hash"], items=expected)
        policy(home, "scout", [], token)
        call("/v1/prime", 403, event=event)
        assert log.read_text() == text
        policy(home, "scout", grants, token)
        if server == blood:
            saved = log.with_suffix(".saved")
            log.rename(saved)
            log.symlink_to(saved)
            call("/v1/prime", 500, event=event)
            assert saved.read_text() == text
            log.unlink()
            os.link(saved, log)
            call("/v1/prime", 500, event=event)
            assert saved.read_text() == text
            log.unlink()
            os.mkfifo(log, mode=0o600)
            call("/v1/prime", 500, event=event)
            log.unlink()
            saved.rename(log)
            log.chmod(0o644)
            call("/v1/prime", 500, event=event)
            assert log.read_text() == text
            log.chmod(0o600)
        stack.close()
        if server == blood:
            with log.open("ab") as stream:
                stream.write(b'{"decision_id":"')
            damaged = log.read_bytes()
            sock = start(stack, blood, home)
            cached = call("/v1/prime", event=event, standing_hash=first["standing"]["hash"])
            stack.close()
            recovered = log.read_bytes()
            assert recovered.startswith(damaged + b"\n"), "torn row absorbed the next decision"
            line = recovered[len(damaged) + 1:]
            assert line.endswith(b"\n") and line.count(b"\n") == 1
            decision = json.loads(line)
            assert decision["decision_id"] == cached["decision_id"] and decision["items"] == expected
        sock = start(stack, rust, home)
        refs = [expected[-1]["ref"], pinned, "unshown", older]
        episode = call(route, 201, kind="episode", content="Answered about the gate.",
                       payload={"prime": cached["decision_id"], "cited": refs})["id"]
        file = home / ".local/share/botd-mem/minds/scout" / (episode + ".md")
        assert f'cited_ids = ["{pinned}", "{older}"]' in file.read_text()
        after = call("/v1/prime", event=event)
        assert [i["id"] for i in after["cued"]["items"]] == [older, newer]
        print("private decision log, cached standing, Rust citation resolution and reranking passed", server)


run(rust)
run(blood)
