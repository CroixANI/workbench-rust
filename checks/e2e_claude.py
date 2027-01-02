"""End-to-end check of one chat with the real Claude Code CLI.

Usage: python3 checks/e2e_claude.py <workbench binary> <empty data folder> <existing project folder>
It uses a little Claude subscription, so it runs only when the owner asks. It starts a grilling chat
on the cheapest model, answers the first question form and declines everything else.
"""
import sys, time
from harness import Program

BIN, HOME, CWD = sys.argv[1:4]
app = Program(BIN, HOME, CWD, 4395)
call, check = app.call, app.check
try:
    text = "When an upload fails because of a network timeout, the app should try again instead of showing an error."
    chat = call("chats", {"provider": "claude", "folder": CWD, "settings": {"model": "haiku", "effort": "low"}, "text": text, "stage": "grilling"})
    check("chat started", chat.get("id", "").startswith("WB-"), str(chat)[:200])
    cid, answered, seen, end = chat["id"], 0, 0, time.time() + 180
    while time.time() < end:
        if seen >= len(app.events):
            time.sleep(0.05)
            continue
        event = app.events[seen]
        seen += 1
        if event["chat"] != cid:
            continue
        if event["type"] == "request":
            question = event["input"]["questions"][0] if event["kind"] == "questions" else None
            print(f"  request [{event['kind']}]:", question["question"][:110] if question else event["tool"])
            if question and answered < 1:
                answered += 1
                reply = {"option_id": "allow", "answers": {question["question"]: question["options"][0]["label"]}}
            else:
                reply = {"option_id": "deny", "message": "That is enough for this test."}
            call(f"chats/{cid}/respond", {"request_id": event["request_id"], **reply})
        elif event["type"] == "assistant":
            print("  assistant:", event["text"][:160].replace("\n", " "))
        elif event["type"] == "error":
            check("no error from the CLI", False, event["text"][:300])
        elif event["type"] == "status" and not event["running"]:
            break
    else:
        check("the turn ended", False, "timed out")
    history = call(f"chats/{cid}")
    kinds = [e["type"] for e in history["events"]]
    check("the assistant answered", "assistant" in kinds, str(kinds))
    check("usage was reported", "usage" in kinds and history["chat"]["cost_usd"] > 0)
    check("the conversation can be continued", bool(history["chat"]["provider_session_id"]))
finally:
    sys.exit(app.stop())
