#!/usr/bin/env bash
# Every text file is LF, in the index and in this checkout (.gitattributes:
# `* text=auto eol=lf`); files marked -text are kept as published.
{
set -u
cd "$(dirname "$0")/../.."
bad="$(git ls-files --eol | awk '$3 != "attr/-text" && ($1 == "i/crlf" || $1 == "i/mixed" || $2 == "w/crlf" || $2 == "w/mixed")')"
if [ -n "$bad" ]; then
  echo "CRLF where LF belongs ($(printf '%s\n' "$bad" | wc -l) files):"
  printf '%s\n' "$bad" | head -20
  exit 1
fi
echo "ok: every text file is LF"
exit
}
