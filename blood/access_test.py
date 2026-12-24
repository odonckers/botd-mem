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

    # A real AF_UNIX peer can queue an invalid response before the same EPIPE.
    # Keep the JSON correct so the fixture equality check alone cannot catch it.
    denial = json.dumps(result[1]).encode()
    length = str(len(denial)).encode()
    size = b"Content-Length: " + length
    status = b"HTTP/1.1 403 Forbidden\r\n"
    cases = {
        "malformed header": size + b"\r\nBroken",
        "space before colon": b"Bad : value\r\n" + size,
        "folded field": b"X-Test: a\r\n b\r\n" + size,
        "control byte": b"X-Test: a\x00b\r\n" + size,
        "bare LF": b"X-Test: a\n" + size,
        "missing length": b"Connection: close",
        "invalid length": b"Content-Length: invalid",
        "signed length": b"Content-Length: +" + length,
        "conflicting lengths": size + b"\r\ncontent-length: 1",
        "duplicate length": size + b"\r\n" + size,
        "transfer encoding": b"Transfer-Encoding: identity\r\n" + size,
    }
    wires = {name: status + fields + b"\r\n\r\n" + denial for name, fields in cases.items()}
    valid_wire = status + size + b"\r\n\r\n" + denial
    wires["extra bytes"] = valid_wire + b"x"
    wires["truncated"] = valid_wire[:-1]
    wires["wrong status"] = valid_wire.replace(b"403", b"200", 1)
    wires["no response"] = b""

    with socket.socket(socket.AF_UNIX) as listener:
        endpoint = str(root / "early.sock")
        listener.bind(endpoint)
        listener.listen()
        listener.settimeout(3)

        def reply_before_body(client, data):
            if data != payload.encode():
                return send(client, data)
            with listener.accept()[0] as peer:
                peer.settimeout(3)
                with peer.makefile("rb") as request:
                    assert request.readline().startswith(b"POST ")
                    while (line := request.readline()) != b"\r\n":
                        assert line
                peer.sendall(wire)
            after_close(client, data)

        accepted = []
        for name, wire in wires.items():
            broken.clear()
            with patch.object(HTTPConnection, "send", reply_before_body):
                try:
                    exchange(None, endpoint, agent, token, "POST", path, payload)
                except BrokenPipeError:
                    pass
                else:
                    accepted.append(name)
            assert broken == [True], name
        assert not accepted, accepted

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
