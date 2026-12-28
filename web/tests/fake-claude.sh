#!/bin/sh
# Stands in for Claude Code. What it does depends on a word in the prompt.
prompt="$(cat)"
echo "$prompt" > "$HOME/prompt"
echo '{"type":"system","subtype":"init","session_id":"sid","model":"claude-opus-5-6"}'
case "$prompt" in
  *change-first*) printf 'two\nthree\n' > src/a.txt; echo new > src/b.txt;;
  *change-second*) echo four >> src/a.txt; rm README.md;;
  *work-outside*)
    echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"cd ~/other && ./change.sh; echo 1 > ~/notes.txt"}}]}}'
    echo 2 > "$HOME/other/README.md"; mkdir -p "$HOME/other/src"; echo 2 > "$HOME/other/src/new.ts"
    echo 1 > "$HOME/notes.txt"; mkdir -p src; echo x > src/c.txt;;
  *start-server*) setsid nohup python3 -m http.server "$FAKE_SERVER_PORT" --bind 127.0.0.1 >/dev/null 2>&1 </dev/null & sleep 1;;
  *take-long*) exec sleep 40;;
esac
echo '{"type":"result","subtype":"success","session_id":"sid","is_error":false}'
