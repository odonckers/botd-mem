"""Check policy replacement while the service receives a write."""
from contextlib import ExitStack
from http.client import HTTPConnection, HTTPResponse
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
from unittest.mock import patch

from replay import exchange, policy, start


def replace(path, data):
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False) as f:
        json.dump(data, f)
    os.replace(f.name, path)


with ExitStack() as stack:
    root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
    file = root / "access.json"
    token = "ab"*32
    agent = "scout"
    env = dict(HOME=root, MEMD_TEST_HOME=root, XDG_RUNTIME_DIR=root, BOTD_MEM_ACCESS_FILE=file)
    for data in (None, {"version": 1, "grants": [], "extra": 1}):
        if data is not None:
            replace(file, data)
        p = subprocess.run([sys.argv[1], "serve"], env=env, timeout=3, capture_output=True)
        assert p.returncode == 1 and not (root / "botd-mem/memory.sock").exists()
    policy(root, agent, ["remember", "list"], token)
    valid = json.loads(file.read_text())
    sock = start(stack, sys.argv[1], root)
    path = "/v1/memories"

    def listing(status):
        code, body = exchange(None, sock, agent, token, "GET", path, "")
        assert code == status
        if status == 200:
            assert body["memories"] == []

    listing(200)
    policy(root, agent, [], token)
    payload = '{"kind":"fact","content":"denied"}'
    send = HTTPConnection.send
    broken = []

    def after_close(client, data):
        if data != payload.encode():
            return send(client, data)
        # Hold the body until the real server rejects the headers and closes.
        poll = select.poll()
        poll.register(client.sock, select.POLLHUP)
        assert any(events & select.POLLHUP for _, events in poll.poll(3000))
        try:
            send(client, data)
        except BrokenPipeError:
            broken.append(True)
            raise

    with patch.object(HTTPConnection, "send", after_close):
        result = exchange(None, sock, agent, token, "POST", path, payload)
    assert broken == [True]
    assert result == (403, {"error": {"code": "forbidden", "message": "Memory access denied."}})
    replace(file, valid)
    listing(200)
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(3)
        conn.connect(str(sock))
        # A small write can finish before the server authenticates the headers.
        # Exceed the Linux Unix socket send buffer plus the first 4 KiB read
        # so sendall must wait for the authenticated body loop to drain bytes.
        conn.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 4096)
        capacity = conn.getsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF)
        body = b" " * (capacity + 8192) + b'{"kind":"fact","content":"denied"}'
        head = (f"POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
                f"Memory-Agent: {agent}\r\nAuthorization: Bearer {token}\r\n"
                f"Content-Type: application/json\r\nContent-Length: {len(body)}\r\n\r\n")
        conn.sendall(head.encode() + body[:-1])
        policy(root, agent, [], token)
        conn.sendall(body[-1:])
        response = HTTPResponse(conn)
        response.begin()
        assert response.status == 403
        assert json.loads(response.read())["error"]["code"] == "forbidden"
    grant = valid["grants"][0]
    for invalid in (grant | {"expires": 1}, grant | {"calls": ["list", "list"]},
                    grant | {"extra": True}, grant | {"agent": "../scout"}):
        replace(file, {"version": 1, "grants": [invalid]})
        listing(403)
    replace(file, valid)
    file.chmod(0o644)
    listing(403)
    replace(file, valid)
    listing(200)
    print("invalid policies, expiry and mid-request revocation passed")
