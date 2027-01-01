#!/usr/bin/env bash
# Every action a workflow uses is pinned to a commit, with its version
# beside it: a tag can be moved to other code, a commit can't.
{
set -u
cd "$(dirname "$0")/../.."
loose="$(grep -rnE '^\s*(-\s*)?uses:\s*[^ ]+' .github/workflows | grep -vE 'uses:\s*\./|@[0-9a-f]{40}\s+#\s+\S+')"
if [ -n "$loose" ]; then
  echo "FAIL actions not pinned to a commit (uses: owner/repo@<sha> # <version>):"
  echo "$loose"
  exit 1
fi
echo "ok   every action is pinned to a commit"
# And every tool an action installs, to a version (the action checks it
# against its manifest's hash): without one, it's whatever is latest.
loose="$(grep -rnE '^\s*tool:' .github/workflows | grep -vE 'tool:\s*[A-Za-z0-9_-]+@[0-9][^, ]*(,\s*[A-Za-z0-9_-]+@[0-9][^, ]*)*\s*$')"
if [ -n "$loose" ]; then
  echo "FAIL tools not pinned to a version (tool: name@<version>,...):"
  echo "$loose"
  exit 1
fi
echo "ok   every installed tool is pinned to a version"
exit
}
