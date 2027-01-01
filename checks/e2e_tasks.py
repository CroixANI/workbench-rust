"""End-to-end check of the task flow through the HTTP API, with the real Claude Code CLI.

Usage: python3 checks/e2e_tasks.py <path to workbench binary> <empty data folder> <existing project folder>
It starts the program, creates a task, renders a stage prompt, and runs one grilling discussion,
answering the first question form and declining everything else. It uses a little Claude subscription.
"""
import json, os, re, subprocess, sys, threading, time, urllib.request, urllib.error
BIN, HOME, CWD = sys.argv[1:4]
env = dict(os.environ, WORKBENCH_NO_OPEN="1", WORKBENCH_HOME=HOME, WORKBENCH_PORT="4396")
p = subprocess.Popen([os.path.abspath(BIN)], stdout=subprocess.PIPE, text=True, env=env, cwd=CWD)
for line in p.stdout:
    m = re.search(r"(http://127\.0\.0\.1:\d+)/\?token=(\w+)", line)
    if m: base, token = m.groups(); break
def call(path, body=None):
    req = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(),
                                 headers={"X-Workbench-Token": token, "Content-Type": "application/json"})
    try: return json.loads(urllib.request.urlopen(req, timeout=20).read())
    except urllib.error.HTTPError as e: return {"http": e.code, **json.loads(e.read())}
events = []
def listen():
    for raw in urllib.request.urlopen(f"{base}/api/events?token={token}", timeout=300):
        raw = raw.decode().strip()
        if raw.startswith("data: "): events.append(json.loads(raw[6:]))
threading.Thread(target=listen, daemon=True).start(); time.sleep(0.3)
try:
    st = call("/api/state")
    print("stages:", [(s["id"], s["title"]["ru"]) for s in st["stages"]])
    print("tasks made from earlier conversations:", [(t["id"], t["title"][:28]) for t in st["tasks"]])
    print("their discussions:", [(s["task"], s["stage"] or "-") for s in st["sessions"]])
    print("no title ->", call("/api/tasks", {"folder": CWD, "title": " "}))
    task = call("/api/tasks", {"folder": CWD, "title": "Retry failed uploads",
        "description": "When an upload fails because of a network timeout, the app should try again instead of showing an error."})
    print("created task:", task["id"], "in project", task["project"])
    print("edited:", call(f"/api/tasks/{task['project']}/{task['id']}", {"title": "Retry uploads after a timeout"})["title"])
    prompt = call(f"/api/tasks/{task['project']}/{task['id']}/prompt/grilling")["text"]
    print("prompt head:", prompt.splitlines()[3], "| mentions folder:", "/tasks/" + task["id"] in prompt, "| chars:", len(prompt))
    print("unknown stage ->", call(f"/api/tasks/{task['project']}/{task['id']}/prompt/nope"))
    print("bad model ->", call("/api/sessions", {"provider": "claude", "project": task["project"], "task": task["id"], "stage": "grilling", "settings": {"model": "x"}}))
    s = call("/api/sessions", {"provider": "claude", "project": task["project"], "task": task["id"], "stage": "grilling", "settings": {"model": "haiku", "effort": "low"}})
    sid = s["id"]; print("discussion:", s["stage"], s["settings"], "cwd ok:", s["cwd"] == CWD)
    call(f"/api/sessions/{sid}/send", {"text": prompt})
    answered, i, end = 0, 0, time.time() + 150
    while time.time() < end:
        if i >= len(events): time.sleep(0.05); continue
        ev = events[i]; i += 1
        if ev.get("session") != sid: continue
        if ev["type"] == "request":
            q = ev["input"]["questions"][0] if ev["kind"] == "questions" else None
            print(f"  request [{ev['kind']}]:", (q["question"][:110] + " | options: " + ", ".join(o["label"] for o in q["options"])[:120]) if q else ev["tool"])
            if q and answered < 1:
                answered += 1
                call(f"/api/sessions/{sid}/respond", {"request_id": ev["request_id"], "option_id": "allow", "answers": {q["question"]: q["options"][0]["label"]}})
            else:
                call(f"/api/sessions/{sid}/respond", {"request_id": ev["request_id"], "option_id": "deny", "message": "That is enough for this test."})
        elif ev["type"] == "assistant": print("  assistant:", ev["text"][:160].replace("\n", " "))
        elif ev["type"] == "status" and not ev["running"]: break
    else: print("TIMED OUT")
finally:
    p.terminate(); p.wait()
