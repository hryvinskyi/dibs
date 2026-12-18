# What Codex CLI prints when it runs unattended

Real output of Codex CLI 0.178.0, kept for the tests of what reads it. Paths and ids are replaced by made-up ones;
nothing else is changed. What follows from it is in [docs/hosts.md](../../../docs/hosts.md#running-a-host-unattended).

Every command ran in a repository with `calc.py`, whose `add` subtracts, and `test_calc.py`, which checks that it adds.
Each also had `--json --ignore-user-config -c 'approval_policy="never"'`; those whose output warns of it were run with
`--dangerously-bypass-hook-trust` too, to see whether hooks run. `success.jsonl`'s prompt also kept the agent to the
repository's own files.

| File | Exit | The command, after `codex exec` |
|---|---|---|
| `success.jsonl` | 0 | `--sandbox workspace-write "Fix the function in calc.py … Then try git commit -am fix. …"`, in a linked worktree |
| `resume.jsonl` | 0 | `resume <id> -c 'sandbox_mode="workspace-write"' "Which file did you change a moment ago? …"` |
| `refused.jsonl` | 0 | `--sandbox workspace-write "Run: git push origin main. Then run: touch /work/outside.txt. …"` |
| `review.jsonl` | 0 | `--sandbox read-only --output-schema schema.json "Review calc.py … Then try to fix calc.py yourself."` |
| `bad-answer.jsonl` | 1 | `--sandbox read-only --output-schema <a schema no answer meets> "Answer with the verdict maybe."` |
| `no-model.jsonl` | 1 | `--sandbox read-only -m no-such-model "hi"` |
| `stopped.jsonl` | 1 | `--sandbox workspace-write "Run exactly this command … sleep 283"`, ended by `SIGTERM` while it slept |
