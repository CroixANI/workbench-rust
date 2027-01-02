"""End-to-end check of Azure DevOps work items through the HTTP API, with the real `az` CLI.

Usage: python3 checks/e2e_azure.py <workbench binary> <empty data folder> <existing project folder> <organization url> <project name> <word from a work item title>
Needs `az login` done beforehand. It only reads from Azure DevOps. The assistant is a stand-in, so no subscription is used.
"""
import os, sys
from harness import HERE, Program

BIN, HOME, CWD, ORG, PROJECT, WORD = sys.argv[1:7]
app = Program(BIN, HOME, CWD, 4397, {"WORKBENCH_CLAUDE_BIN": os.path.join(HERE, "fake_claude.py")})
call, check = app.call, app.check
try:
    check("not configured at first", call("state")["tracker"]["configured"] is False)
    check("search before setup is refused", call("tracker/search", {"text": WORD}).get("http") == 400)
    check("organization must be an address", call("tracker", {"organization": "name", "project": PROJECT}).get("http") == 400)
    check("settings saved", call("tracker", {"organization": ORG + "/", "project": PROJECT}).get("organization") == ORG)
    found = call("tracker/search", {"text": WORD})
    items = found.get("items", [])
    check("search by title finds items", len(items) > 0, str(found.get("error", f"{len(items)} items")))
    check("no more than twenty", len(items) <= 20)
    first = items[0]
    print("     first:", first["id"], first["kind"], "|", first["state"], "|", first["title"][:60])
    check("items have a kind, a state and a link", all(i["kind"] and i["state"] and i["url"].startswith(ORG) for i in items))
    by_number = call("tracker/search", {"text": str(first["id"])}).get("items", [])
    check("search by number", first["id"] in [i["id"] for i in by_number])
    check("nothing found is an empty list", call("tracker/search", {"text": "zzqqxxyy"}).get("items") == [])
    check("a quote in the text is safe", "items" in call("tracker/search", {"text": "it's"}))

    chat = call("chats", {"provider": "claude", "folder": CWD, "settings": {}, "text": f"Look at {first['url']} please", "items": []})
    app.idle(chat["id"], 1, 60)
    history = call(f"chats/{chat['id']}")
    attached = history["chat"]["items"]
    check("a linked item is attached before the first message", [i["id"] for i in attached] == [first["id"]], str(history["events"][-1])[:200])
    path = os.path.join(HOME, "chats", chat["id"], "items", f"{first['id']}.md")
    text = open(path).read() if os.path.exists(path) else ""
    check("its text is a file in the chat folder", text.startswith(f"# {first['kind']} {first['id']}: "), text[:80])
    check("no HTML in the file", "<div" not in text and "<p>" not in text)
    check("the assistant was pointed at the file", f"{first['id']}.md" in (history["events"][0].get("sent") or ""))
    check("detach", call(f"chats/{chat['id']}/detach", {"item": first["id"]})["items"] == [])
    check("attach again", [i["id"] for i in call(f"chats/{chat['id']}/attach", {"item": first["id"]})["items"]] == [first["id"]])
    missing = call(f"chats/{chat['id']}/attach", {"item": 99999999})
    check("a missing item is an error from az", missing.get("http") == 400, missing.get("error", "")[:120])
finally:
    sys.exit(app.stop())
