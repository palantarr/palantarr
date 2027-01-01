#!/bin/sh
# Keeps a build's cached target directory true to its sources
# (workspace-build.Dockerfile). Cargo goes by mtimes, which say nothing
# across trees (a commit's files carry its time, which can be older than the
# last build from another, and a COPY layer reused for the same bytes keeps
# the times it was first made with): the sources' checksums are kept in the
# cache, and a file whose bytes changed since is touched before a build
# (every file, where there are none yet).
#
#   sh sources.sh changed   before a build: touches what changed
#   sh sources.sh built     after it: keeps the checksums
{
set -eu
case "$1" in
  changed)
    if [ -f target/.sources ]; then
      sha1sum -c --quiet target/.sources 2>/dev/null | sed -n 's/: FAILED.*//p' | xargs -r -d '\n' touch -c
    else
      find . -path ./target -prune -o -type f -exec touch {} +
    fi
    ;;
  built) find . -path ./target -prune -o -type f -print0 | xargs -0 sha1sum >target/.sources ;;
  *) echo "sources.sh: '$1'? (changed, built)" >&2 && exit 2 ;;
esac
exit
}
