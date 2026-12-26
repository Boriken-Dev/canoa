import json, sys, time, threading
lock = threading.Lock()
def out(m):
    with lock:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **m}) + "\n"); sys.stdout.flush()
def upd(u): out({"method": "session/update", "params": {"sessionId": "s1", "update": u}})
def say(t): upd({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}})
answers = {}
stop = threading.Event()
def turn(id, text):
    if "long" in text:
        for i in range(60):
            if stop.is_set() and 'deaf' not in text: break
            say(f"Line {i:03d} of a long answer that has some words in it to wrap around when the window is made narrow.\n\n"); time.sleep(0.12)
    if "step" in text:
        upd({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read notes.txt", "status": "in_progress", "kind": "read"}); time.sleep(0.5)
        upd({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"})
        out({"id": 900, "method": "session/request_permission", "params": {"sessionId": "s1", "toolCall": {"toolCallId": "t2", "title": "Run a command", "kind": "execute", "rawInput": {"command": "echo one\necho two\u200b\nrm -r build"}}, "options": [{"optionId": "a", "name": "Allow", "kind": "allow_once"}, {"optionId": "r", "name": "Reject", "kind": "reject_once"}]}})
        while 900 not in answers: time.sleep(0.05)
        say("Answered: " + json.dumps(answers[900].get("outcome")) + "\n")
    out({"id": id, "result": {"stopReason": "cancelled" if stop.is_set() else "end_turn"}}); stop.clear()
for line in sys.stdin:
    m = json.loads(line); k = m.get("method"); i = m.get("id")
    if k == "initialize": out({"id": i, "result": {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif k == "session/new": out({"id": i, "result": {"sessionId": "s1"}})
    elif k == "session/cancel": stop.set()
    elif k == "session/prompt":
        threading.Thread(target=turn, args=(i, json.dumps(m["params"]["prompt"])), daemon=True).start()
    elif k is None: answers[i] = m.get("result") or {}
    elif i is not None: out({"id": i, "error": {"code": -32601, "message": "no"}})
