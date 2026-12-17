#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
prompt=$(cat)
[ -n "$prompt" ] || exit 4
schema=
for argument in "$@"; do
  [ "$previous" = --output-schema ] && schema=$argument
  previous=$argument
done
if [ -n "$schema" ]; then what=review; else what=implement; fi
n=$(( $(cat "$here/$what-count" 2>/dev/null || echo 0) + 1 ))
echo $n > "$here/$what-count"
echo $what >> "$here/$(basename "$0")-calls"
if [ ! -f "$here/no-hooks" ]; then
  printf '{"session_id":"t-%s","transcript_path":null,"cwd":"%s","hook_event_name":"SessionStart","model":"a-model","permission_mode":"default","source":"startup"}' $what "$PWD" | "@YW@" hook codex session-start > /dev/null 2>&1
fi
echo "{\"type\":\"thread.started\",\"thread_id\":\"t-$what\"}"
echo '{"type":"turn.started"}'
if [ $what = review ]; then
  grep -q '"verdict"' "$schema" || exit 3
  echo '{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"{\"verdict\":\"approve\",\"findings\":[]}"}}'
else
  echo 'fn refund() { skip_zero() }' > refund.rs
  echo '{"type":"item.completed","item":{"id":"i","type":"agent_message","text":"Skipped refunds of zero."}}'
fi
echo '{"type":"turn.completed","usage":{"input_tokens":1,"output_tokens":1}}'
