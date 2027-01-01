#!/bin/sh
# Makes the Playwright image ready for the browser tests: run in it, the
# checkout at /w. The dependencies go to /node_modules, which every file
# under /w finds: the specs in tests/e2e, and each plugin's (plugins/*/e2e).
# The test packages the crates ship (crates/*/e2e: the SDK's kit,
# @palantarr/e2e, and the like) are linked in under their names, as a
# plugin's own repository would install them.
{
set -e
cp /w/tests/e2e/package.json /w/tests/e2e/package-lock.json /
cd /
npm ci --silent --no-audit --no-fund
mkdir -p /node_modules/@palantarr
for p in /w/crates/*/e2e/package.json; do
  ln -sfn "${p%/package.json}" "/node_modules/$(node -p "require('$p').name")"
done
exit
}
