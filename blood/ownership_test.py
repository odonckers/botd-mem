"""Exercise the minds lock independently of the runtime socket lock."""
from contextlib import ExitStack
import fcntl
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

from replay import exchange, policy, start


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp).resolve()
    token = "ab" * 32
    policy(root, "scout", ["list"], token)
    env = dict(HOME=root, MEMD_TEST_HOME=root, XDG_RUNTIME_DIR=root,
               BOTD_MEM_ACCESS_FILE=root / "access.json")
    minds = root / ".local/share/botd-mem/minds"
    directory = root
    for part in minds.relative_to(root).parts:
        directory = directory / part
        directory.mkdir(mode=0o700)

    def refused():
        with subprocess.Popen([sys.argv[1], "serve"], env=env, umask=0o077) as proc:
            try:
                assert proc.wait(timeout=3) == 1
            finally:
                proc.kill()

    original = minds.rename(root / "original")
    minds.symlink_to(original)
    refused()
    minds.unlink()
    original.rename(minds)
    fd = os.open(minds, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        refused()
        assert not (root / "botd-mem/memory.sock").exists()
        fcntl.flock(fd, fcntl.LOCK_UN)
        with ExitStack() as stack:
            sock = start(stack, sys.argv[1], root)
            refused()
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                raise AssertionError("server did not retain the minds lock")

            def listing():
                return exchange(None, sock, "scout", token, "GET", "/v1/memories", "")[0]

            assert listing() == 200
            moved = minds.rename(root / "moved")
            minds.symlink_to(moved)
            assert listing() == 500
            minds.unlink()
            minds.mkdir(mode=0o700)
            assert listing() == 500
            assert not list(minds.iterdir())
            minds.rmdir()
            moved.rename(minds)
            assert listing() == 200
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    finally:
        os.close(fd)
    with ExitStack() as stack:
        sock = start(stack, sys.argv[1], root)
        assert listing() == 200
    launch = subprocess.Popen

    def trailing_home(*args, env, **kwargs):
        for name in ("HOME", "MEMD_TEST_HOME", "XDG_RUNTIME_DIR"):
            env[name] = str(root) + "/"
        return launch(*args, env=env, **kwargs)

    with ExitStack() as stack, patch("replay.subprocess.Popen", trailing_home):
        sock = start(stack, sys.argv[1], root)
        assert listing() == 200
    print("exclusive minds ownership, replacement refusal and crash recovery passed")
