"""Restore the same conflicting files for real Rust and Blood mutation tests."""
from contextlib import ExitStack
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from replay import exchange, policy, start

RUST, BLOOD = sys.argv[1:]
AGENT = "scout"
TOKEN = "ab" * 32
CALLS = ["remember", "read", "edit", "forget", "pin"]
ROUTE = "/v1/memories"
MIND = Path(".local/share/botd-mem/minds/scout")


def call(sock, method, uid="", **fields):
    path = ROUTE + ("/" + uid if uid else "")
    return exchange(None, sock, AGENT, TOKEN, method, path, json.dumps(fields) if fields else "")


def create(sock, content):
    status, data = call(sock, "POST", kind="fact", content=content)
    assert status == 201, data
    return data["id"]


def snapshot(mind):
    return {p.relative_to(mind): p.read_bytes() for p in mind.rglob("*") if p.is_file()}


def invalid_name(server):
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        root = Path(tmp)
        policy(root, AGENT, CALLS + ["import"], TOKEN)
        sock = start(stack, server, root)
        uid = create(sock, "orchard")
        mind = root / MIND
        source = mind / (uid + ".md")
        copy = mind / "copy-\udcff.md"
        copy.write_bytes(source.read_bytes())
        copy.chmod(0o600)
        before = snapshot(mind)
        assert call(sock, "DELETE", uid)[0] == 500
        assert call(sock, "PATCH", uid, content="changed")[0] == 500
        assert call(sock, "PUT", uid + "/pin")[0] == 500
        assert call(sock, "POST", kind="fact", content="another")[0] == 500
        body = json.dumps({"files": [{"path": source.name, "content": source.read_text().replace("orchard", "changed")}]})
        assert exchange(None, sock, AGENT, TOKEN, "POST", "/v1/import", body)[0] == 500
        assert snapshot(mind) == before
        assert call(sock, "GET", uid)[1]["content"] == "orchard"
        copy.unlink()
        assert call(sock, "DELETE", uid)[0] == 204
        assert call(sock, "GET", uid)[0] == 404


def run():
    for server in (RUST, BLOOD):
        invalid_name(server)
    with ExitStack() as homes:
        def home():
            root = Path(homes.enter_context(tempfile.TemporaryDirectory()))
            policy(root, AGENT, CALLS, TOKEN)
            return root

        source = home()
        with ExitStack() as stack:
            sock = start(stack, BLOOD, source)
            a = create(sock, "orchard valid")
            b = create(sock, "orchard stale")
        second = Path(b + ".md")
        file = source / MIND / second
        file.write_bytes(file.read_bytes().replace(b.encode(), a.encode(), 1))
        original = snapshot(source / MIND)
        backup = source / "backup"
        subprocess.run([RUST, "backup", backup], env={"HOME": source}, umask=0o077, check=True)

        def restore():
            root = home()
            subprocess.run([RUST, "restore", backup], env={"HOME": root}, umask=0o077, check=True)
            assert snapshot(root / MIND) == original
            assert (root / MIND / second).stat().st_mode == 0o100600
            return root

        reference = restore()
        with ExitStack() as stack:
            sock = start(stack, RUST, reference)
            conflict = call(sock, "DELETE", a)
            assert conflict[0] == 409 and conflict[1]["error"]["code"] == "conflict"
            assert snapshot(reference / MIND) == original
            # Rust edits the indexed copy. Blood has no persistent winner.
            assert call(sock, "PATCH", a, content="edited")[0] == 200

        # A restored filename need not be a UUID. Only the declared ID matters.
        for server in (RUST, BLOOD):
            named = restore()
            folder = named / MIND
            (folder / second).rename(folder / "garden-notes.md")
            before = snapshot(folder)
            assert before == {Path(a + ".md"): original[Path(a + ".md")],
                              Path("garden-notes.md"): original[second]}
            with ExitStack() as stack:
                sock = start(stack, server, named)
                assert call(sock, "DELETE", a) == conflict
                assert snapshot(folder) == before
                if server == BLOOD:
                    assert call(sock, "PATCH", a, content="edited")[0] == 501
                    for method in ("PUT", "DELETE"):
                        assert call(sock, method, a + "/pin")[0] == 501
                    assert snapshot(folder) == before
            print("garden-notes.md conflict and both files preserved", server)

        edited = restore()
        with ExitStack() as stack:
            sock = start(stack, BLOOD, edited)
            status, error = call(sock, "PATCH", a, content="edited")
            assert status == 501 and error["error"]["code"] == "unsupported", (status, error)
            assert snapshot(edited / MIND) == original

        root = restore()
        mind = root / MIND
        with ExitStack() as stack:
            sock = start(stack, BLOOD, root)
            result = call(sock, "DELETE", a)
        with ExitStack() as stack:
            status, record = call(start(stack, RUST, root), "GET", a)
            assert status == 200 and record["id"] == a
            assert result == conflict, (result, conflict, record["content"])
        assert snapshot(mind) == original
        with ExitStack() as stack:
            sock = start(stack, BLOOD, root)
            policy(root, AGENT, [], TOKEN)
            assert call(sock, "DELETE", a)[0] == 403
            assert call(sock, "PATCH", a, content="edited")[0] == 403
            assert snapshot(mind) == original
            policy(root, AGENT, CALLS, TOKEN)
            other = create(sock, "unrelated")
            assert call(sock, "DELETE", other) == (204, None)
            assert call(sock, "DELETE", a) == conflict
            # A known conflict remains a conflict even with a third invalid row.
            invalid = mind / "invalid.md"
            invalid.write_bytes(b"bad")
            invalid.chmod(0o600)
            assert call(sock, "DELETE", a) == conflict
            invalid.rename(root / "invalid.md")
            alias = mind / "copy.MD"
            (mind / second).rename(alias)
            assert call(sock, "DELETE", a) == conflict
            # Moving the duplicate to a different mind resolves the conflict.
            sibling = mind.parent / "pip"
            sibling.mkdir(mode=0o700)
            alias.rename(sibling / (a + ".md"))
            assert call(sock, "PATCH", a, content="edited")[0] == 200
            assert call(sock, "DELETE", a) == (204, None)
        assert (sibling / (a + ".md")).read_bytes() == original[second]
        with ExitStack() as stack:
            assert call(start(stack, RUST, root), "GET", a)[0] == 404
        unknown = restore()
        row = unknown / MIND / second
        with ExitStack() as stack:
            sock = start(stack, BLOOD, unknown)

            def rejected():
                before = snapshot(unknown / MIND)
                for method, fields in (("PATCH", {"content": "edited"}), ("DELETE", {})):
                    status, error = call(sock, method, a, **fields)
                    assert status == 500 and error["error"]["code"] == "internal"
                    assert snapshot(unknown / MIND) == before

            for data in (b"unreadable", b"\xff", b"x" * 1048577):
                row.write_bytes(data)
                rejected()
            row.write_bytes(original[second])
            row.chmod(0o644)
            rejected()
            row.chmod(0o600)
            saved = unknown / "saved"
            row.rename(saved)
            row.symlink_to(saved)
            rejected()
            assert row.is_symlink() and saved.read_bytes() == original[second]
        print("duplicate mutation, resolution and Rust reattachment passed")


run()
