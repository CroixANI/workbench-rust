#!/usr/bin/env python3
"""A stand-in for the Claude Code CLI that speaks its stream-json protocol with canned answers.

It costs nothing, so the interface can be clicked through without a subscription:
set WORKBENCH_CLAUDE_BIN to this file. What it does depends on a word in the message:
  "grill"   asks two questions with the question tool, then answers
  "run"     asks permission for a Bash command, then answers
  "slow"    takes six seconds
  anything  streams a short answer with one tool call
"""
import json, sys, time

def out(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()

def read():
    line = sys.stdin.readline()
    return json.loads(line) if line else None

def say(text):
    for word in text.split(" "):
        out({"type": "stream_event", "parent_tool_use_id": None,
             "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": word + " "}}})
        time.sleep(0.01)
    out({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}})

def tool(tool_id, name, tool_input, result):
    out({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tool_id, "name": name, "input": tool_input}]}})
    out({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": tool_id, "content": result}]}})

def ask(request_id, name, tool_input):
    """Send a request and wait for the user's reply; None when the turn was stopped."""
    out({"type": "control_request", "request_id": request_id,
         "request": {"subtype": "can_use_tool", "tool_name": name, "input": tool_input}})
    while True:
        message = read()
        if message is None or message.get("request", {}).get("subtype") == "interrupt":
            return None
        if message.get("type") == "control_response":
            return message["response"]["response"]

QUESTIONS = {"questions": [
    {"question": "How large can one export be?", "header": "Size", "multiSelect": False, "options": [
        {"label": "Up to 10 000 rows", "description": "Stream the file in the request"},
        {"label": "Unlimited", "description": "Background job and a download link"},
        {"label": "Not known yet", "description": "Check production data first"}]},
    {"question": "Who may run the export?", "header": "Access", "multiSelect": True, "options": [
        {"label": "Managers", "description": "Everyone with Orders.Read"},
        {"label": "Administrators", "description": "Only the admin role"}]},
]}

total, turn = 0.0, 0
while True:
    message = read()
    if message is None:
        break
    if message.get("type") != "user":
        continue
    turn += 1
    text = str(message["message"]["content"])
    if turn == 1:
        out({"type": "system", "subtype": "init", "session_id": "fake-session", "model": "claude-fake-1", "apiKeySource": "none"})
    lowered = text.lower()
    if "grill" in lowered:
        say("### What the code does today\nThe `orders` controller has list and detail endpoints, no export.")
        reply = ask(f"q{turn}", "AskUserQuestion", QUESTIONS)
        if reply and reply.get("behavior") == "allow":
            say("Noted: " + json.dumps(reply["updatedInput"].get("answers", {}), ensure_ascii=False))
        elif reply:
            say("No answers. You said: " + reply.get("message", ""))
    elif "run" in lowered:
        command = {"command": 'dotnet test tests/Orders.Api.Tests --filter "FullyQualifiedName~Export"'}
        reply = ask(f"p{turn}", "Bash", command)
        if reply and reply.get("behavior") == "allow":
            tool(f"t{turn}", "Bash", command, "Passed!  - Failed: 0, Passed: 12")
            say("All twelve export tests pass.")
        elif reply:
            say("I did not run it.")
    else:
        if "slow" in lowered:
            time.sleep(6)
        tool(f"t{turn}", "Grep", {"pattern": 'MapGet\\("', "path": "src/"}, "src/Orders/Endpoints.cs:14\nsrc/Orders/Endpoints.cs:22")
        say("Two things decide the design:\n\n- how many rows one export may hold;\n- who is allowed to run it.\n\n"
            "```\napp.MapGet(\"/orders/export\", Export)\n   .RequireAuthorization(\"Orders.Read\");\n```\n\nI received "
            + str(len(text)) + " characters.")
    total += 0.12
    out({"type": "result", "subtype": "success", "is_error": False, "duration_ms": 1500, "total_cost_usd": total,
         "usage": {"input_tokens": 100, "output_tokens": 50}, "modelUsage": {"claude-fake-1": {"costUSD": total}}})
