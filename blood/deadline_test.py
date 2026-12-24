"""A stalled local client must release the socket for the next request."""
from contextlib import ExitStack
import json
from pathlib import Path
import socket
import sys
import tempfile
import time

from replay import exchange, policy, start


with ExitStack() as stack:
    root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
    token = "ab" * 32
    policy(root, "scout", ["remember", "list"], token)
    sock = start(stack, sys.argv[1], root)
    route = "/v1/memories"
    auth = f"Memory-Agent: scout\r\nAuthorization: Bearer {token}\r\n".encode()

    def next_client():
        status, reply = exchange(None, sock, "scout", token, "GET", route + "?limit=1", "")
        assert status == 200
        return reply["memories"]

    def peer():
        client = socket.socket(socket.AF_UNIX)
        client.settimeout(5)
        client.connect(str(sock))
        return client

    with peer() as stalled:
        stalled.sendall(b"GET /v1/")
        time.sleep(1.5)
        stalled.sendall(b"memories")
        stalled.settimeout(2.6)
        assert stalled.recv(1024) == b""
        assert not next_client()
    payload = b'{"kind":"fact","content":"never stored"}'
    with peer() as stalled:
        stalled.sendall(b"POST /v1/memories HTTP/1.1\r\n" + auth +
                        f"Content-Length: {len(payload)}\r\n\r\n".encode() + payload[:-1])
        assert not next_client()
        assert stalled.recv(1024) == b""
    with peer() as client:
        client.sendall(b"GET /v1/memories HTTP/1.1\r\n" + auth)
        time.sleep(.05)
        client.sendall(b"\r\n")
        assert client.recv(1024).startswith(b"HTTP/1.1 200 ")
    for _ in range(20):
        body = json.dumps({"kind": "fact", "content": "x" * 20000})
        assert exchange(None, sock, "scout", token, "POST", route, body)[0] == 201
    with peer() as stalled:
        stalled.sendall(b"GET /v1/memories HTTP/1.1\r\n" + auth + b"\r\n")
        assert stalled.recv(16).startswith(b"HTTP/1.1 200 ")
        assert next_client()
    status, page = exchange(None, sock, "scout", token, "GET", route, "")
    assert status == 200 and len(page["memories"]) == 20
    print("stalled header, body and response released, complete large response passed")
