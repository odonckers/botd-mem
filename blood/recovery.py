"""Crash a disposable service during replacement, restore and verify with Rust."""
from contextlib import ExitStack
import json
from pathlib import Path
import resource
import signal
import socket
import subprocess
import sys
import tempfile

from replay import exchange, policy, start

BLOOD, LEGACY, RUST = sys.argv[1:]
TOKEN = "ab" * 32
AGENT = "scout"
CALLS = ["remember", "edit", "read", "list", "prime_with_person"]
TEXT = '# gate\n\n"orchard" & <café>\n+++\n'


def interrupt():
    # The kernel stops a staged write after 512 bytes. The next write raises
    # SIGXFSZ before rename, leaving the previously committed file in place.
    resource.setrlimit(resource.RLIMIT_FSIZE, (512, 512))
    signal.signal(signal.SIGXFSZ, signal.SIG_DFL)


def call(sock, method, path, body=None, status=200):
    code, data = exchange(None, sock, AGENT, TOKEN, method, path,
                          "" if body is None else json.dumps(body))
    assert code == status, (code, data)
    return data


def check(server, home, mid):
    with ExitStack() as stack:
        sock = start(stack, server, home)
        record = call(sock, "GET", "/v1/memories/" + mid)
        assert record["pinned"]
        assert record["content"] == TEXT and record["id"] == mid
        result = call(sock, "GET", "/v1/memories?q=orchard")
        assert result["memories"] == [record]
        prime = call(sock, "POST", "/v1/prime", {"event": {"text": "orchard"}})
        assert prime["standing"]["items"][0]["id"] == mid
        assert prime["standing"]["items"][0]["content"] == TEXT
        return prime["context_hash"]


with tempfile.TemporaryDirectory() as temp, tempfile.TemporaryDirectory() as fresh:
    root, restored = Path(temp), Path(fresh)
    policy(root, AGENT, CALLS, TOKEN)
    with ExitStack() as stack:
        sock = start(stack, BLOOD, root)
        mid = call(sock, "POST", "/v1/memories", dict(kind="fact", content="amber"), 201)["id"]
        path = "/v1/memories/" + mid
        call(sock, "PATCH", path, dict(content=TEXT))
        assert not call(sock, "GET", "/v1/memories?q=amber")["memories"]
        policy(root, AGENT, CALLS + ["pin", "export", "import"], TOKEN)
        bundle = call(sock, "GET", "/v1/export")
        assert [f["path"] for f in bundle["files"]] == [mid + ".md"]
        assert call(sock, "POST", "/v1/import", bundle) == {"imported": 1, "refused": []}
        assert call(sock, "PUT", path+"/pin")["pinned"]
        policy(root, AGENT, [], TOKEN)
        call(sock, "GET", path, status=403)
    with ExitStack() as stack:
        sock = start(stack, LEGACY, root, preexec_fn=interrupt, stderr=subprocess.PIPE)
        call(sock, "GET", path, status=403)
        policy(root, AGENT, CALLS, TOKEN)
        try:
            call(sock, "PATCH", path, dict(content="x"*10000))
        except ConnectionError:
            pass
        else:
            raise AssertionError("expected an interrupted write")
        with socket.socket(socket.AF_UNIX) as peer:
            assert peer.connect_ex(str(sock)) != 0
    source = root / ".local/share/botd-mem/minds/scout"
    assert any(p.stat().st_size == 512 for p in source.iterdir())
    result = check(LEGACY, root, mid)
    backup = root / "backup"
    for action, home in (("backup", root), ("restore", restored)):
        subprocess.run([RUST, action, backup], env={"HOME": home}, check=True, umask=0o077)
    policy(restored, AGENT, CALLS, TOKEN)
    relative = Path(".local/share/botd-mem/minds/scout") / (mid + ".md")
    assert (restored / relative).read_bytes() == (root / relative).read_bytes()
    assert check(BLOOD, restored, mid) == result
    assert check(RUST, root, mid) == result
    print("restart, restore, Markdown, IDs, Rust recall and Priming hash passed")
