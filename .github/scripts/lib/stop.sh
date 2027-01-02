# shellcheck shell=bash
# Ending a process a script started.

# Ends each of the background processes $@ ($!), and nothing else. Git
# Bash's own `kill` ends every program Windows says has that parent, and a
# parent's number outlives it: reused by what's being ended, its other
# children (Docker Desktop, once) go too.
stop_process() {
  local pid windows
  for pid in "$@"; do
    if windows="$(cat "/proc/$pid/winpid" 2>/dev/null)" && [ -n "$windows" ]; then
      MSYS_NO_PATHCONV=1 taskkill /F /PID "$windows" >/dev/null 2>&1 || true
    else
      kill "$pid" 2>/dev/null || true
    fi
  done
}
