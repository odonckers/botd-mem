"""Send exact header bytes without an HTTP library normalizing them."""
from contextlib import ExitStack
from pathlib import Path
import socket
import sys
import tempfile

from replay import policy, start


def request(sock, agent, token, extra=b""):
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(3)
        conn.connect(str(sock))
        conn.sendall(b"GET /v1/memories HTTP/1.1\r\nHost: localhost\r\n"
                     b"Memory-Agent: " + agent + b"\r\n"
                     b"Authorization: Bearer " + token + b"\r\n" + extra +
                      b"Connection: close\r\n\r\n")
        with conn.makefile("rb") as reply:
            return int(reply.readline().split()[1])


for server in sys.argv[1:]:
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        token = b"ab"*32
        policy(root, "scout", ["list"], token.decode())
        sock = start(stack, server, root)
        assert request(sock, b"scout", token) == 200
        assert request(sock, b"chief", token) == 403
        assert request(sock, b"scout", b"cd"*32) == 403
        assert request(sock, b"scout\r", token) == 400
        assert request(sock, b"scout\n", token) == 400
        assert request(sock, b"scout", token, b"X-Test: a\nb\r\n") == 400
        for suffix in (b"\x0b", b"\x00", b"\x7f"):
            assert request(sock, b"scout"+suffix, token) == 400
        for suffix in (b"\r", b"\n", b"\x0b", b"\x00", b"\x7f"):
            assert request(sock, b"scout", token+suffix) == 400
        assert request(sock, b"scout\t ", token) == 200
        print("scoped header framing passed", server)
