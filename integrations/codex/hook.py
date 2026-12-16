#!/usr/bin/env python3
"""Bridge Codex command hooks to the session used by the stdio server."""
import json
import re
import subprocess
import sys

EVENTS = {
    "SessionStart": "session-started",
    "UserPromptSubmit": "prompt-submitted",
    "PreToolUse": "before-tool",
    "PostToolUse": "after-tool",
    "SubagentStop": "agent-ended",
    "Stop": "stopped",
    "SessionEnd": "session-ended",
}


def patch_paths(patch):
    """In an update a leading space marks context, even when the text looks like a header."""
    updating = False
    for raw in patch.split("\n"):
        line = raw.rstrip() if updating else raw.strip()
        header = re.fullmatch(r"\*\*\* (Add File|Update File|Delete File): (.+)", line)
        if header:
            updating = header[1] == "Update File"
            yield header[2]
        elif updating and line.startswith("*** Move to: "):
            yield line.removeprefix("*** Move to: ")


def request(data):
    event = data["hook_event_name"]
    body = {"protocol": 1, "session": data["session_id"], "cwd": data["cwd"]}
    agent = data.get("agent_id")
    if agent:
        body["agent"] = agent
    if event in ("PreToolUse", "PostToolUse", "UserPromptSubmit"):
        body["thread"] = "subagent" if agent else "main"
    if event == "PreToolUse":
        name = data["tool_name"]
        tool = {"kind": "other"}
        if name == "Bash":
            tool = {"kind": "shell", "command": data["tool_input"]["command"]}
        elif name == "apply_patch":
            patch = data["tool_input"]["command"]
            tool = {"kind": "edit", "paths": list(patch_paths(patch))}
        body["tool"] = tool
    return EVENTS[event], body


def response(event, reply):
    result = {}
    if reply.get("notice"):
        result["systemMessage"] = reply["notice"]
    if event == "PreToolUse" and reply["decision"] == "deny":
        result["hookSpecificOutput"] = {
            "hookEventName": event, "permissionDecision": "deny",
            "permissionDecisionReason": reply["reason"],
        }
    elif reply.get("context"):
        if event in ("SessionStart", "PostToolUse", "UserPromptSubmit", "PreToolUse"):
            result["hookSpecificOutput"] = {
                "hookEventName": event, "additionalContext": reply["context"],
            }
        else:
            result["systemMessage"] = reply["context"]
    return result


def main():
    data = json.load(sys.stdin)
    event, body = request(data)
    run = subprocess.run([sys.argv[1], "hook", sys.argv[2], event], cwd=body["cwd"],
                         input=json.dumps(body), text=True, stdout=subprocess.PIPE, check=True)
    print(json.dumps(response(data["hook_event_name"], json.loads(run.stdout))))


if __name__ == "__main__":
    main()
