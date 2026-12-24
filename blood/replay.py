"""Compare pinned memory v1 exchanges over separate owner sockets."""
import argparse
from contextlib import ExitStack
from datetime import datetime, timedelta
from hashlib import sha256
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time
from uuid import UUID

DIGEST = "37ac45ffd4d3900988da92709de5811ca9f7d10a1b0c3389d07e0a3c5014a39b"


def digest(text):
    return sha256(text.encode()).hexdigest()


def policy(root, agent, calls, token):
    grants = [dict(agent=agent, calls=calls, token_sha256=digest(token),
                   expires=int(time.time() * 1000) + 120000)] if calls else []
    with tempfile.NamedTemporaryFile("w", dir=root, delete=False) as out:
        json.dump(dict(version=1, grants=grants), out)
    os.replace(out.name, root / "access.json")


def start(stack, server, root, **options):
    sock = root / "botd-mem/memory.sock"
    env = dict(HOME=root, XDG_RUNTIME_DIR=root, BOTD_MEM_ACCESS_FILE=root / "access.json",
               MEMD_TEST_HOME=root)
    proc = stack.enter_context(subprocess.Popen([server, "serve"], env=env, umask=0o077, **options))
    stack.callback(proc.kill)
    for _ in range(250):
        assert proc.poll() is None, "server exited"
        try:
            with socket.socket(socket.AF_UNIX) as probe:
                probe.connect(str(sock))
            assert sock.stat().st_mode & 0o777 == 0o600
            return sock
        except (FileNotFoundError, ConnectionRefusedError):
            time.sleep(.02)
    raise TimeoutError(sock)


def early_denial(sock):
    # HTTPResponse tolerates broken headers and ignores bytes past Content-Length.
    # These one-shot fixtures require one small, complete response through EOF.
    with sock.makefile("rb") as stream:
        wire = stream.read(16385)
    head, separator, body = wire.partition(b"\r\n\r\n")
    if len(wire) > 16384 or not separator or not body:
        return None
    status, *fields = head.split(b"\r\n")
    if not re.fullmatch(rb"HTTP/1\.1 403 [\t -~]*", status):
        return None
    length = None
    for field in fields:
        if not re.fullmatch(rb"[!#$%&'*+.^_`|~0-9A-Za-z-]+:[\t -~]*", field):
            return None
        name, value = field.split(b":", 1)
        if name.lower() == b"transfer-encoding":
            return None
        if name.lower() == b"content-length":
            if length is not None:
                return None
            length = value.strip(b" \t")
    if length != str(len(body)).encode():
        return None
    return body


def exchange(client, sock, agent, token, method, path, body):
    if client:
        env = {"MEMLIB_TEST_TOKEN": token} if token else {}
        output = subprocess.check_output([client, sock, agent, "exchange", method, path, body],
                                         env=env, text=True, timeout=5)
        status, data = output.split("\n", 1)
        return int(status), json.loads(data) if data.strip() else None
    conn = HTTPConnection("localhost", timeout=5)
    conn.sock = socket.socket(socket.AF_UNIX)
    conn.sock.settimeout(5)
    conn.sock.connect(str(sock))
    headers = {"Memory-Agent": agent, "Content-Type": "application/json", "Connection": "close"}
    if path == "/v1/capabilities":
        headers = {"Connection": "close"}
    elif token:
        headers["Authorization"] = "Bearer " + token
    try:
        payload = body.encode()
        headers["Content-Length"] = str(len(payload))
        conn.request(method, path, headers=headers)
        try:
            if payload:
                conn.send(payload)
        except BrokenPipeError:
            # A revoked grant can close the socket before the body write.
            # Only a queued denial can explain this race. Never retry a write.
            data = early_denial(conn.sock)
            if data is None:
                raise
            return 403, json.loads(data)
        response = conn.getresponse()
        data = response.read()
        return response.status, json.loads(data) if data else None
    finally:
        conn.close()


def bind(expected, actual, ids, times, uid=None):
    if isinstance(expected, list):
        return [bind(e, a, ids, times) for e, a in zip(expected, actual, strict=True)]
    if not isinstance(expected, dict):
        return ids.get(expected, expected)
    uid = expected.get('id', uid)
    result = {}
    for key, value in expected.items():
        if key in ("recorded_at", "updated_at"):
            stamp = actual[key]
            assert datetime.fromisoformat(stamp.replace("Z", "+00:00")).utcoffset() == timedelta(0)
            result[key] = times.setdefault((uid, key), stamp)
        elif key == "decision_id":
            assert UUID(actual[key]).version == 7
            result[key] = actual[key]
        else:
            result[key] = bind(value, actual[key], ids, times, uid)
    return result


def prime(expected, active):
    layer = expected["cued"]
    for item in layer["items"]:
        uid = UUID(item["id"]).hex
        n = 8
        while sum(UUID(i).hex.startswith(uid[:n]) for i in active) > 1:
            n += 1
        day = item["source"]["recorded_at"][:10]
        text = layer["text"].replace(item["ref"], uid[:n])
        text = text.replace('recorded="2026-12-24"', f'recorded="{day}"')
        layer["text"], item["ref"] = text, uid[:n]
        block = text[text.index("<memory "):text.index("</memory>")+9]
        item["tokens"] = (len(block.encode("utf-16-le")) + 7) // 8
    context = {name: expected[name].get("text", "") for name in ("cued", "recent", "standing")}
    expected["context_hash"] = digest(json.dumps(context, separators=(",", ":"), ensure_ascii=False))


def replay(args):
    data = args.fixture.read_bytes()
    assert sha256(data).hexdigest() == DIGEST
    fixture = json.loads(data)
    agent = fixture["agent"]
    ids, times, owners, decisions = {}, {}, {}, set()
    with ExitStack() as stack:
        for owner, token in (("a", "ab"*32), ("b", "cd"*32)):
            root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            policy(root, agent, fixture["calls"], token)
            owners[owner] = root, token, start(stack, args.server, root), set()
        for step in fixture["steps"]:
            root, token, sock, active = owners[step["owner"]]
            if step.get("revoke"):
                policy(root, agent, [], token)
            method, path = step["method"], step["path"]
            for old, new in ids.items():
                path = path.replace(old, new)
            body = json.dumps(step["body"]) if "body" in step else step.get("raw", "")
            if method in ("POST", "PATCH"):
                time.sleep(.025)
            status, actual = exchange(args.client, sock, agent, "" if step.get("omit_token") else token,
                                      method, path, body)
            expected = step["expect"]
            assert status == expected["status"], (step["name"], status, actual)
            if status == 201:
                uid = actual["id"]
                assert UUID(uid).version == 7 and uid not in ids.values()
                ids[expected["body"]["id"]] = uid
                active.add(uid)
            elif status == 204:
                active.remove(path.split("/")[-1])
            if method == "PATCH" and status == 200:
                previous = times.pop((expected["body"]["id"], "updated_at"))
                assert actual["updated_at"] != previous
            if args.preview and path == "/v1/capabilities":
                expected["body"]["server"]["name"] = "memd"
                expected["body"]["calls"] = ["prime", "remember", "list", "read", "edit", "pin", "forget"]
                print("DIFF discovery: memd omits export, import")
            want = bind(expected.get("body"), actual, ids, times)
            if path == "/v1/prime" and status == 200:
                assert actual["decision_id"] not in decisions
                decisions.add(actual["decision_id"])
                prime(want, active)
            assert actual == want, (step["name"], actual, want)
            print(step["name"], status)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("fixture", type=Path)
    parser.add_argument("server")
    parser.add_argument("--client")
    parser.add_argument("--preview", action="store_true")
    replay(parser.parse_args())
