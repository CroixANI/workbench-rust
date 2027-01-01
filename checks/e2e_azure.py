"""End-to-end check of the Azure DevOps list through the HTTP API, with the real `az` CLI.

Usage: python3 checks/e2e_azure.py <workbench binary> <empty data folder> <existing project folder> <organization url> <project name>
Needs `az login` done beforehand. It only reads from Azure DevOps: lists work items and turns one into a local task.
"""
import json, os, re, subprocess, sys, urllib.request, urllib.error
BIN, HOME, CWD, ORG, PROJECT = sys.argv[1:6]
env = dict(os.environ, WORKBENCH_NO_OPEN="1", WORKBENCH_HOME=HOME, WORKBENCH_PORT="4397")
p = subprocess.Popen([os.path.abspath(BIN)], stdout=subprocess.PIPE, text=True, env=env, cwd=CWD)
for line in p.stdout:
    m = re.search(r"(http://127\.0\.0\.1:\d+)/\?token=(\w+)", line)
    if m: base, token = m.groups(); break
def call(path, body=None):
    req = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(),
                                 headers={"X-Workbench-Token": token, "Content-Type": "application/json"})
    try: return json.loads(urllib.request.urlopen(req, timeout=120).read())
    except urllib.error.HTTPError as e: return {"http": e.code, **json.loads(e.read())}
failed = []
def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail else ""))
    if not ok: failed.append(name)
try:
    check("not configured at first", call("/api/state")["tracker"]["configured"] is False)
    check("items before setup are refused", call("/api/tracker/items").get("http") == 400)
    check("organization must be an address", call("/api/tracker", {"organization": "name", "project": PROJECT}).get("http") == 400)
    saved = call("/api/tracker", {"organization": ORG + "/", "project": PROJECT})
    check("settings saved", saved.get("configured") is True and saved["organization"] == ORG.rstrip("/"), saved.get("error", ""))
    check("default query names the project", PROJECT in saved["default_query"] and saved["query"] == "")
    check("settings are in config.json next to the stages",
          {"azure", "stages"} <= set(json.load(open(os.path.join(HOME, "config.json")))))
    mine = call("/api/tracker/items")
    check("default query lists my open work", isinstance(mine.get("items"), list), f"{len(mine.get('items', []))} items; {mine.get('error', '')}")
    everything = f"select [System.Id], [System.WorkItemType], [System.Title], [System.State], [System.AssignedTo], [System.Description] from WorkItems where [System.TeamProject] = '{PROJECT}' order by [System.Id]"
    call("/api/tracker", {"organization": ORG, "project": PROJECT, "query": everything})
    items = call("/api/tracker/items").get("items", [])
    check("a custom query is used", len(items) >= len(mine.get("items", [])) and len(items) > 0, f"{len(items)} items")
    for it in items[:5]: print("     ", it["id"], it["kind"], "|", it["state"], "|", it["title"][:50], "|", len(it["description"]), "chars")
    check("no HTML is left in descriptions", not any(re.search(r"</?(div|span|li|ol|ul|p|br|h\d)\b", it["description"]) for it in items))
    check("links point at the organization", all(it["url"].startswith(ORG.rstrip("/") + "/") for it in items))
    nothing = call("/api/tracker", {"organization": ORG, "project": PROJECT, "query": "select [System.Id] from WorkItems where [System.Id] = 99999999"})
    check("an empty result is an empty list", call("/api/tracker/items").get("items") == [])
    call("/api/tracker", {"organization": ORG, "project": PROJECT, "query": "select [System.Id] from Nowhere"})
    bad = call("/api/tracker/items")
    check("a bad query shows the tracker's own error", bad.get("http") == 400 and "TF" in bad.get("error", ""), bad.get("error", "")[:90])
    call("/api/tracker", {"organization": ORG, "project": PROJECT, "query": ""})

    item = next((it for it in items if it["description"]), items[0])
    check("a bad folder is refused", call("/api/tracker/import", {"id": item["id"], "folder": "/no/such/folder"}).get("http") == 400)
    check("a missing work item is refused", call("/api/tracker/import", {"id": 99999999, "folder": CWD}).get("http") == 400)
    task = call("/api/tracker/import", {"id": item["id"], "folder": CWD})
    check("a work item becomes a task with its number", task.get("id") == str(item["id"]) and task["title"] == item["title"], task.get("error", ""))
    check("the task remembers where it came from",
          task["source"]["kind"] == "azure" and task["source"]["id"] == item["id"] and task["source"]["url"] == item["url"])
    check("the description came along", task["description"] == item["description"])
    again = call("/api/tracker/import", {"id": item["id"], "folder": CWD})
    check("starting twice gives the same task", again.get("id") == task["id"] and again["created"] == task["created"])
    check("the task is in the list once", [t["id"] for t in call("/api/state")["tasks"]].count(task["id"]) == 1)
    prompt = call(f"/api/tasks/{task['project']}/{task['id']}/prompt/refinement").get("text", "")
    check("a stage prompt is filled in with the task", item["title"] in prompt)
finally:
    p.terminate()
print("FAILED: " + ", ".join(failed) if failed else "all passed")
sys.exit(1 if failed else 0)
