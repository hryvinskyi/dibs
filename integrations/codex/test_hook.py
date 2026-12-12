import unittest

from hook import request, response


class CodexHooks(unittest.TestCase):
    def event(self, name, **values):
        return request(dict(hook_event_name=name, session_id="s1", cwd="/work", **values))

    def test_patch_checks_both_ends_of_move_and_all_files(self):
        patch = """*** Begin Patch
*** Add File: a b
+*** Delete File: content
   *** Update File: x
*** Move to: y
@@
 *** Delete File: example.txt
-old
+new
*** Delete File: z
*** End Patch"""
        event, body = self.event("PreToolUse", tool_name="apply_patch", tool_input={"command": patch})
        self.assertEqual(event, "before-tool")
        self.assertEqual(body["tool"], {"kind": "edit", "paths": ["a b", "x", "y", "z"]})

    def test_bash_and_denial(self):
        _, body = self.event("PreToolUse", tool_name="Bash", tool_input={"command": "pwd"})
        self.assertEqual(body["tool"], {"kind": "shell", "command": "pwd"})
        reply = response("PreToolUse", {"decision": "deny", "reason": "held"})
        self.assertEqual(reply["hookSpecificOutput"], {
            "hookEventName": "PreToolUse", "permissionDecision": "deny",
            "permissionDecisionReason": "held",
        })
        self.assertEqual(response("PreToolUse", {"decision": "no_objection"}), {})

    def test_session_and_agent_lifetimes(self):
        self.assertEqual(self.event("SessionStart"),
                         ("session-started", {"session": "s1", "protocol": 1, "cwd": "/work"}))
        self.assertEqual(self.event("Stop")[0], "stopped")
        self.assertEqual(self.event("SessionEnd")[0], "session-ended")
        event, body = self.event("SubagentStop", agent_id="a1")
        self.assertEqual((event, body["agent"]), ("agent-ended", "a1"))
        self.assertEqual(self.event("PostToolUse", agent_id="a1")[1]["thread"], "subagent")
        reply = response("PostToolUse", {"decision": "no_objection", "context": "update"})
        self.assertEqual(reply["hookSpecificOutput"]["additionalContext"], "update")
