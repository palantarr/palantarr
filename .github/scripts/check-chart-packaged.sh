#!/usr/bin/env bash
# The charts as a release packages them, held to the release's own checks
# before there is one: every image pinned (to a digest made up here), each
# chart packed, and check-chart-pinned.sh run on the packages.
#   bash .github/scripts/check-chart-packaged.sh
{
set -euo pipefail
cd "$(dirname "$0")/../.."
# Inside the checkout, by a relative path: every tool here takes it as it is.
work="$(mktemp -d target/chart-packaged.XXXXXX 2>/dev/null || { mkdir -p target && mktemp -d target/chart-packaged.XXXXXX; })"
trap 'rm -rf "$work"' EXIT
cp -r deploy/helm "$work/helm"
for chart in "$work"/helm/*/; do
  node --input-type=module -e '
    import { readFileSync, writeFileSync } from "node:fs";
    import { pinChart } from "./.github/scripts/pin-digests.mjs";
    const [file, ...components] = process.argv.slice(1);
    writeFileSync(file, pinChart(readFileSync(file, "utf8"), "ghcr.io/o/images", components, "0.0.1", () => `sha256:${"a".repeat(64)}`));
  ' "${chart}values.yaml" $(bash .github/scripts/plugins.sh matrix | tr -d '[]"\r' | tr , ' ')
  helm package "$chart" --version 0.0.1 --app-version 0.0.1 -d "$work/dist" >/dev/null
done
bash .github/scripts/check-chart-pinned.sh "$work/dist"
exit
}
