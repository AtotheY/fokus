"""Exercise the packaged daemon against a disposable hosts file on macOS."""
import json
import re
from pathlib import Path
import socket
import subprocess
import tempfile
import time

CONTENTS = Path(__file__).resolve().parents[1] / "dist/Nomore.app/Contents"
BINARY = CONTENTS / "MacOS/fokus-helper"



def request(endpoint, payload, delay=0):
    with socket.socket(socket.AF_UNIX) as client:
        client.settimeout(4)
        client.connect(str(endpoint))
        # Darwin can inherit O_NONBLOCK from the listener. A client need not send
        # the request in the same instant it connects.
        time.sleep(delay)
        client.sendall(json.dumps(payload).encode())
        client.shutdown(socket.SHUT_WR)
        return json.load(client.makefile())


with tempfile.TemporaryDirectory(prefix="nomore-", dir="/tmp") as folder:
    root = Path(folder)
    hosts = root / "hosts"
    endpoint = root / "control.sock"
    original = "127.0.0.1 localhost\n# external entry\n192.0.2.1 existing.test\n"
    hosts.write_text(original)
    (root / "rules.json").write_text(json.dumps({
        "sites": ["x.com", "reddit.com", "instagram.com"],
        "schedule": {"enabled": False, "start": 540, "end": 1020, "days": [0]},
        "focusUntil": int(time.time()) + 120, "breakUntil": 0, "siteBreaks": {}
    }))
    worker = subprocess.Popen([BINARY, "--sandbox", root])
    try:
        for _ in range(100):
            if endpoint.exists():
                break
            time.sleep(0.05)
        state = request(endpoint, {"type": "status"}, delay=0.1)
        assert len(state["blocked"]) == 3 and state["problem"] is None
        assert state["rules"]["strictMode"] is False
        state = request(endpoint, {"type": "strict", "enabled": True})
        assert state["strictUntil"] == state["rules"]["focusUntil"]
        worker.terminate()
        worker.wait(timeout=4)
        endpoint.unlink()
        worker = subprocess.Popen([BINARY, "--sandbox", root])
        for _ in range(100):
            if endpoint.exists():
                break
            time.sleep(0.05)
        assert request(endpoint, {"type": "strictStatus"}) == {"strictUntil": state["strictUntil"]}
        assert "strict session" in request(endpoint, {"type": "strict", "enabled": False})["error"]
        def earn(site):
            result = request(endpoint, {"type": "break", "minutes": 5, "site": site})
            for index in range(3):
                q = result["challenge"]
                assert "answer" not in q and q["solved"] == index
                assert q["level"] == 7 + index
                a, b, c = map(int, re.findall(r"[0-9]+", q["question"]))
                answer = a * b + (c*c if "²" in q["question"] else -c)
                result = request(endpoint, {"type": "answer", "id": q["id"], "answer": answer})
            assert "rules" in result, result
            assert "error" in request(endpoint, {"type":"answer", "id":q["id"], "answer":answer})
            return result

        assert "error" in request(endpoint, {"type":"endFocus"})
        assert "error" in request(endpoint, {"type":"math", "questions":1, "difficulty":1})
        assert "error" in request(endpoint, {"type":"break","site":"x.com","minutes":241})
        assert "0.0.0.0 x.com" in hosts.read_text()
        assert "challenge" in request(endpoint, {"type":"break","site":"x.com","minutes":5})
        assert "0.0.0.0 x.com" in hosts.read_text()
        state = earn("x.com")
        assert state["rules"]["siteBreaks"]["x.com"] == state["rules"]["focusUntil"]
        assert "0.0.0.0 x.com" not in hosts.read_text()
        assert "0.0.0.0 old.reddit.com" in hosts.read_text()
        app = {"id":"org.example.social", "name":"Test app"}
        state = request(endpoint, {"type":"group","change":{"op":"addApp","id":1,"app":app}})
        key = "app:" + app["id"]
        assert key in state["blockedApps"], state
        assert key not in earn(key)["blockedApps"]
        assert key in request(endpoint, {"type":"resume","site":key})["blockedApps"]
        assert not earn(None)["blocked"]
        assert hosts.read_text() == original
        assert "reddit.com" in request(endpoint, {"type":"resume","site":None})["blocked"]
    finally:
        worker.terminate()
        worker.wait(timeout=4)
print("Nomore sandbox passed website, app, session, strict recovery state and hosts restoration checks.")
