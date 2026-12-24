"""Match path discovery without opening a socket or touching a store."""
from pathlib import Path
import subprocess
import sys
import tempfile

rust, blood = sys.argv[1:]


def result(exe, env, *args):
    proc = subprocess.run([exe, "paths", *args], env=env, timeout=5, capture_output=True)
    return proc.returncode, proc.stdout, proc.stderr


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    home = str(root / "home with spaces")
    xdg = ["XDG_" + name for name in ("CONFIG_HOME", "DATA_HOME", "CACHE_HOME", "STATE_HOME", "RUNTIME_DIR")]
    overrides = {key: str(root / key) + "/" for key in xdg}
    for env in ({}, {"HOME": home}, {"HOME": home + "/"},
                {"HOME": home, **overrides},
                {"HOME": home, **dict.fromkeys(xdg, "relative")},
                {"HOME": home, **dict.fromkeys(xdg, "")},
                {"HOME": home, "XDG_STATE_HOME": str(root / "état")},
                {"HOME": home, "XDG_RUNTIME_DIR": home, "MEMD_TEST_HOME": home}):
        expected = result(rust, env)
        actual = result(blood, env)
        assert actual == expected, (env, actual, expected)
        if env:
            assert actual[0] == 0 and len(actual[1].splitlines()) == 5
    for name in ["XDG_RUNTIME_DIR", "HOME", *xdg[:-1]]:
        env = {"HOME": home, name: bytes(root) + b"/invalid-\xff"}
        code, out, err = result(blood, env)
        assert (code, out) == (1, b""), (name, code, out)
        assert err == f"memd: {name} must be valid UTF-8\n".encode(), (name, err)
    assert result(blood, {"HOME": home}, "extra")[:2] == (2, b"")
    assert not list(root.iterdir())
    print("paths, XDG overrides, fallback, invalid UTF-8, missing HOME and no side effects passed")
