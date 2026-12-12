#!/usr/bin/env python3
"""A minimal MCP server over stdio for tests: one tool, `roll_d6`, plus `fail`."""
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    msg = json.loads(line)
    method, mid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {
            "protocolVersion": msg["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "dice", "version": "1.0"}}})
    elif method == "tools/list":
        send({"jsonrpc": "2.0", "id": mid, "result": {"tools": [
            {"name": "roll_d6", "description": "Roll a six-sided die.",
             "inputSchema": {"type": "object", "properties": {"times": {"type": "integer"}}}},
            {"name": "fail", "description": "Always fails.", "inputSchema": {"type": "object"}}]}})
    elif method == "tools/call":
        name = msg["params"]["name"]
        args = msg["params"].get("arguments") or {}
        if name == "roll_d6":
            text = "rolled " + ",".join(["4"] * int(args.get("times", 1)))
            send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": text}]}})
        else:
            send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "boom"}], "isError": True}})
    elif mid is not None:
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
