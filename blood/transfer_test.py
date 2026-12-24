"""Round-trip Markdown across independent scoped services."""
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile
from uuid import NAMESPACE_URL, uuid5

from replay import exchange, policy, start


def run(server, rollback):
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        home = Path(tmp)
        token = "ab" * 32
        policy(home, "scout", ["export", "import", "read", "list", "prime_with_person"], token)
        sock = start(stack, server, home)
        mind = home / ".local/share/botd-mem/minds/scout"

        def call(path, fields=None, status=200):
            method = "GET" if fields is None else "POST"
            code, body = exchange(None, sock, "scout", token, method, "/v1/" + path,
                                  "" if fields is None else json.dumps(fields))
            assert code == status, (server, path, code, body)
            return body

        def snapshot():
            return {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in mind.glob("*.md")}

        call("export?mind=person", status=403)
        call("import?mind=person", {"files": []}, 403)
        assert call("export") == {"files": []}
        assert call("import", {"files": []}) == {"imported": 0, "refused": []}
        errors = [call("import", body, 400) for body in ({}, {"files": 3}, {"files": [{}]})]
        ids = [f"{n:08x}-7c2b-7f3d-9e41-2a5b6c7d8e9f" for n in (1, 2)]
        files = [dict(path=uid + ".md", content=f'+++\nid = "{uid}"\nkind = "fact"\n'
                      'recorded_at = 2026-01-01T00:00:00.260000001Z\nwritten_by = "agent"\n'
                      'source_type = "inferred"\npinned = true\nsubject_ids = []\n+++\n'
                      f'orchard {i} & 🪴\n+++\n\n') for i, uid in enumerate(ids)]
        a, b = files
        conflict = call("import", {"files": [b, a, dict(a, path="other.md")]}, 409)
        assert not snapshot()
        invalid = [dict(a, path=p) for p in ("../a.md", "/tmp/a.md", "folder\\a.md", "x.txt")]
        invalid.append(dict(path="notes/draft.md", content="no header"))
        answer = call("import", {"files": [dict(b, path="folder/note.MD"), *invalid, a]})
        assert answer["imported"] == 2 and len(answer["refused"]) == len(invalid)
        assert call("export") == {"files": files}
        before = snapshot()
        assert call("import", {"files": files}) == {"imported": 2, "refused": []}
        assert snapshot() == before
        updated = dict(a, content=a["content"].replace("orchard 0", "new"))
        call("import", {"files": [updated, b, a]}, 409)
        call("import", {"files": [updated, {"path": 3}]}, 400)
        assert snapshot() == before
        assert call("import", {"files": [updated]})["imported"] == 1
        assert call("memories/" + ids[0])["content"] == "new & 🪴\n+++\n"
        expected = {"files": [updated, b]}
        assert call("export") == expected
        before = snapshot()
        stack.close()
        sock = start(stack, rollback, home)
        assert call("export") == expected
        assert snapshot() == before
        name = "folder/écho.md"
        uid = str(uuid5(NAMESPACE_URL, "botmemd:import/scout/" + name))
        simple = {"files": [dict(path=name, content='+++\nkind = "fact"\n+++\nA note.\n')]}
        assert call("import", simple) == {"imported": 1, "refused": []}
        note = call("memories/" + uid)
        assert note["content"] == "A note." and note["source_type"] == "user_stated"
        assert note["written_by"] == "person" and not note["pinned"]
        text = (mind / (uid + ".md")).read_text()
        stamp = note["recorded_at"]
        if "." in stamp:
            stamp = stamp[:-1].rstrip("0") + "Z"
        assert text == f'+++\nkind = "fact"\nid = "{uid}"\nrecorded_at = {stamp}\n+++\nA note.\n', text
        before = snapshot()
        assert call("import", simple)["imported"] == 1
        assert snapshot() == before
        assert call("export")["files"][-1]["content"] == text
        prime = call("prime", {"event": {"text": "note"}})
        item = prime["cued"]["items"][0]
        assert item["id"] == uid and item["source"]["source_trust"] == "t1_verified_user"
        assert 'source="user_stated" trust="t1_verified_user" by="person"' in prime["cued"]["text"]
        if rollback == blood:
            damaged = mind / a["path"]
            damaged.write_bytes(b"broken")
            before = snapshot()
            changed = dict(b, content=b["content"].replace("orchard", "changed"))
            assert call("import", {"files": [changed, a]}, 500)["error"]["code"] == "internal"
            assert snapshot() == before
            assert [f["path"] for f in call("export")["files"]] == [b["path"], uid + ".md"]
            damaged.rename(home / "outside")
            damaged.symlink_to(home / "outside")
            call("import", {"files": [a]}, 500)
            call("export", status=500)
            assert damaged.is_symlink() and (home / "outside").read_bytes() == b"broken"
        return errors, conflict, answer


rust, blood = sys.argv[1:]
reference = run(rust, blood)
actual = run(blood, rust)
assert actual == reference, (actual, reference)
print("export, import, errors, conflicts, idempotence and both rollback directions matched")
