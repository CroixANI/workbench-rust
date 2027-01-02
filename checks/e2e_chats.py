"""End-to-end check of the chat flow through the HTTP API, with stand-ins for `claude` and `az`.

Usage: python3 checks/e2e_chats.py <workbench binary>
It costs nothing and needs no login, so `checks/all.sh` and CI run it. It starts chats, attaches
work items, answers a question form and a permission request, settles, renames and removes.
"""
import os, shutil, sys, tempfile
from harness import HERE, Program

home = tempfile.mkdtemp(prefix="workbench-e2e-")
repo = os.path.join(home, "repo")
os.mkdir(repo)
fakes = {"WORKBENCH_CLAUDE_BIN": os.path.join(HERE, "fake_claude.py"), "WORKBENCH_AZ_BIN": os.path.join(HERE, "fake_az.py")}
app = Program(sys.argv[1], os.path.join(home, "data"), repo, 4396, fakes)
call, check = app.call, app.check
new_chat = lambda text, **more: call("chats", {"provider": "claude", "folder": repo, "settings": {"model": "haiku"}, "text": text, **more})
try:
    state = call("state")
    check("starts empty, first chat will be WB-1", state["chats"] == [] and state["next_number"] == 1)
    check("search before setup is refused", call("tracker/search", {"text": "export"}).get("http") == 400)
    check("organization must be an address", call("tracker", {"organization": "name", "project": "Shop"}).get("http") == 400)
    check("tracker saved", call("tracker", {"organization": "https://dev.azure.com/example", "project": "Shop"})["configured"])
    found = call("tracker/search", {"text": "export"})["items"]
    check("search by title", len(found) == 6 and found[0]["url"].endswith("/Shop/_workitems/edit/4120"), f"{len(found)} items")
    check("search by number", [i["id"] for i in call("tracker/search", {"text": "#4177"})["items"]] == [4177])
    check("nothing found is an empty list", call("tracker/search", {"text": "zzz"})["items"] == [])
    check("one letter is refused", call("tracker/search", {"text": "e"}).get("http") == 400)

    check("empty message is refused", new_chat("  ").get("http") == 400)
    check("unknown model is refused", new_chat("x", settings={"model": "nope"}).get("http") == 400)
    check("unknown folder is refused", new_chat("x", folder=repo + "-missing").get("http") == 400)
    link = "https://dev.azure.com/example/Shop/_workitems/edit/4101"
    chat = new_chat(f"CSV export of the filtered order list, see #4120 and {link}. Simplest design?", items=[4177])
    check("chat has a number and a title", (chat["id"], chat["title"]) == ("WB-1", "CSV export of the filtered order list, see…"), chat["title"])
    app.idle("WB-1", 1)
    app.wait("suggestion for the bare number", lambda events: any(e["type"] == "suggestion" for e in events))
    history = call("chats/WB-1")
    items = {i["id"]: i for i in history["chat"]["items"]}
    check("picked and linked items are attached, the bare number is not", sorted(items) == [4101, 4177])
    first = history["events"][0]
    check("the assistant was pointed at the item files", "4177.md" in first["sent"] and "4101.md" in first["sent"])
    check("the item file holds the text", "comma breaks the row" in open(os.path.join(home, "data", "chats", "WB-1", "items", "4177.md")).read())
    suggested = [e["item"]["id"] for e in history["events"] if e["type"] == "suggestion"]
    check("the bare number is offered", suggested == [4120])
    check("cost is added up", abs(history["chat"]["cost_usd"] - 0.12) < 1e-9)
    check("attach", [i["id"] for i in call("chats/WB-1/attach", {"item": 4120})["items"]] == [4177, 4101, 4120])
    check("attaching a missing item fails", "TF401232" in call("chats/WB-1/attach", {"item": 1}).get("error", ""))
    check("detach", [i["id"] for i in call("chats/WB-1/detach", {"item": 4101})["items"]] == [4177, 4120])

    check("unknown stage is refused", call("chats/WB-1/send", {"text": "x", "stage": "nope"}).get("http") == 400)
    call("chats/WB-1/send", {"text": "grill me", "stage": "grilling"})
    app.wait("question form", lambda events: any(e["type"] == "request" and e["kind"] == "questions" for e in events))
    request = [e for e in app.events if e["type"] == "request"][-1]
    waiting = [c for c in call("state")["chats"] if c["id"] == "WB-1"][0]
    check("the chat list knows a question is waiting", waiting["running"] and len(waiting["pending"]) == 1)
    check("sending while it works is refused", call("chats/WB-1/send", {"text": "x"}).get("http") == 400)
    answers = {q["question"]: q["options"][0]["label"] for q in request["input"]["questions"]}
    call("chats/WB-1/respond", {"request_id": request["request_id"], "option_id": "allow", "answers": answers})
    app.idle("WB-1", 2)
    events = call("chats/WB-1")["events"]
    staged = [e for e in events if e["type"] == "user"][-1]
    check("the stage prompt wraps the message", staged["text"] == "grill me" and "## What I need now: grilling" in staged["sent"])
    check("the new item is announced once", "4120.md" in staged["sent"] and "4177.md" not in staged["sent"])
    check("answers reached the assistant", "Up to 10 000 rows" in events[-2]["text"], events[-2]["text"][:80])

    call("chats/WB-1/send", {"text": "run the tests"})
    app.wait("permission request", lambda events: any(e["type"] == "request" and e["kind"] == "permission" for e in events))
    request = [e for e in app.events if e["type"] == "request"][-1]
    call("chats/WB-1/respond", {"request_id": request["request_id"], "option_id": "deny"})
    app.idle("WB-1", 3)
    check("a denied tool does not run", call("chats/WB-1")["events"][-2]["text"] == "I did not run it.")

    check("model can change between turns", call("chats/WB-1/settings", {"model": "opus"})["settings"]["model"] == "opus")
    check("rename", call("chats/WB-1/rename", {"title": " CSV export "})["title"] == "CSV export")
    check("settle", call("chats/WB-1/settle", {"settled": True})["settled"] is True)
    second = new_chat("Retry policy experiment")
    app.idle("WB-2", 1)
    check("second chat is WB-2", second["id"] == "WB-2")
    check("remove", call("chats/WB-2/remove", {}).get("ok") is True and not os.path.exists(os.path.join(home, "data", "chats", "WB-2")))
    check("a removed chat is gone", call("chats/WB-2").get("http") == 400)
    state = call("state")
    check("a removed number is not given out again", state["next_number"] == 3 and [c["id"] for c in state["chats"]] == ["WB-1"])
finally:
    result = app.stop()
    shutil.rmtree(home, ignore_errors=True)
    sys.exit(result)
