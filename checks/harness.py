"""What the end-to-end checks share: start the program, call its HTTP API, listen to its events."""
import json, os, re, subprocess, threading, time, urllib.request, urllib.error

HERE = os.path.dirname(os.path.abspath(__file__))


class Program:
    def __init__(self, binary, home, cwd, port, extra_env=None):
        env = dict(os.environ, WORKBENCH_NO_OPEN="1", WORKBENCH_HOME=home, WORKBENCH_PORT=str(port), **(extra_env or {}))
        self.process = subprocess.Popen([os.path.abspath(binary)], stdout=subprocess.PIPE, text=True, env=env, cwd=cwd)
        for line in self.process.stdout:
            found = re.search(r"(http://127\.0\.0\.1:\d+)/\?token=(\w+)", line)
            if found:
                self.base, self.token = found.groups()
                break
        self.events, self.failed = [], []
        threading.Thread(target=self._listen, daemon=True).start()
        time.sleep(0.3)

    def _listen(self):
        for raw in urllib.request.urlopen(f"{self.base}/api/events?token={self.token}", timeout=600):
            raw = raw.decode().strip()
            if raw.startswith("data: "):
                self.events.append(json.loads(raw[6:]))

    def call(self, path, body=None):
        """GET without a body, POST with one. A refusal comes back as {"http": status, "error": text}."""
        request = urllib.request.Request(
            self.base + "/api/" + path, data=None if body is None else json.dumps(body).encode(),
            headers={"X-Workbench-Token": self.token, "Content-Type": "application/json"})
        try:
            return json.loads(urllib.request.urlopen(request, timeout=120).read())
        except urllib.error.HTTPError as error:
            return {"http": error.code, **json.loads(error.read())}

    def wait(self, what, found, seconds=30):
        """Wait until `found(events)` is true; events are everything heard so far."""
        end = time.time() + seconds
        while time.time() < end:
            if found(self.events):
                return True
            time.sleep(0.05)
        self.check(what, False, "timed out")
        return False

    def idle(self, chat, turns, seconds=30):
        """Wait until the chat has finished `turns` turns."""
        done = lambda events: sum(1 for e in events if e["chat"] == chat and e["type"] == "status" and not e["running"]) >= turns
        return self.wait(f"{chat} finished turn {turns}", done, seconds)

    def check(self, name, ok, detail=""):
        print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail else ""))
        if not ok:
            self.failed.append(name)

    def stop(self):
        self.process.terminate()
        self.process.wait()
        print("\n" + ("ALL CHECKS PASSED" if not self.failed else f"{len(self.failed)} FAILED: {self.failed}"))
        return 1 if self.failed else 0
