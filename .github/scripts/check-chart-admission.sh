#!/usr/bin/env bash
# The signature policy covers every pod in the namespace: an image is checked
# against the signer trusted for it, and an image no signer covers is refused.
# The installer's policy takes its plugin images from the trusted registries
# only (what it admits is checked live, by verify).
# The repository's chart, or the one given (packaged).
{
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/lib/rendered.sh"

APP="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/deploy/helm/palantarr}"
fail=0
set_trusted=(--set admissionPolicy.enabled=true
  --set 'admissionPolicy.trusted[0].images=ghcr.io/palantarr/images/*'
  --set 'admissionPolicy.trusted[0].issuer=https://issuer.example'
  --set 'admissionPolicy.trusted[0].subjectRegExp=^first$'
  --set 'admissionPolicy.trusted[0].repository=first-org/first-repo'
  --set 'admissionPolicy.trusted[1].images=registry.example/plugins/*'
  --set 'admissionPolicy.trusted[1].issuer=https://other-issuer.example'
  --set 'admissionPolicy.trusted[1].subjectRegExp=^second$')

k="$(helm template p "$APP" "${set_trusted[@]}")"
has "$k" '"registry.example/plugins/*"' "kyverno: the second signer's images aren't verified"
has "$k" '"^second$"' "kyverno: the second signer isn't trusted"
has "$k" 'githubWorkflowRepository: "first-org/first-repo"' "kyverno: another repository's build of the signer's workflow passes"
lacks "$(printf '%s\n' "$k" | sed -n '/"\^second\$"/,/url:/p')" 'githubWorkflowRepository' "kyverno: a signer that pins no repository pins one"
own="$(helm show values "$APP" | sed -n 's/^ *image: \(.*@sha256:.*\)$/\1/p' | sort -u)"
has "$k" 'image: "ghcr.io/palantarr/images/* | registry.example/plugins/* | ' "kyverno: an image no signer covers isn't refused"
while read -r image; do
  has "$k" "| $image" "kyverno: the chart's own $image is refused"
done <<<"$own"
has "$k" '=(ephemeralContainers):' "kyverno: an ephemeral container isn't checked"
has "$k" '- Pod/ephemeralcontainers' "kyverno: a debug container added later isn't checked"
lacks "$(printf '%s\n' "$k" | sed -n '/^kind: Policy/,/^---/p')" 'matchLabels:' "kyverno: only palantarr's own pods are checked"

s="$(helm template p "$APP" "${set_trusted[@]}" --set admissionPolicy.engine=sigstore)"
has "$s" 'glob: "registry.example/plugins/*"' "sigstore: the second signer's images aren't verified"
has "$s" '"https://other-issuer.example"' "sigstore: the second signer isn't trusted"
has "$s" 'githubWorkflowRepo: "first-org/first-repo"' "sigstore: another repository's build of the signer's workflow passes"
while read -r image; do
  has "$s" "glob: \"$image\"" "sigstore: the chart's own $image is refused"
done <<<"$own"

# palantarr's own signer is its own repository's build, by default.
d="$(helm template p "$APP" --set admissionPolicy.enabled=true)"
has "$d" 'githubWorkflowRepository: "palantarr/palantarr"' "default: palantarr's signer pins no repository"
# ...from main or a release's vX.Y.Z tag, and no other ref.
subject="$(printf '%s\n' "$d" | sed -n 's/^ *subjectRegExp: "\(.*\)"$/\1/p' | sed 's/\\\\/\\/g')"
built="https://github.com/palantarr/palantarr/.github/workflows/images.yml@"
for ref in refs/heads/main refs/tags/v1.2.0 refs/tags/v10.20.30; do
  grep -qE -- "$subject" <<<"$built$ref" || { echo "FAIL default: palantarr's signer refuses $ref"; fail=1; }
done
for ref in refs/tags/vtest refs/tags/v1 refs/tags/v1.2.0/x refs/tags/v1.2.0-rc.1 refs/heads/main-x refs/heads/feature; do
  ! grep -qE -- "$subject" <<<"$built$ref" || { echo "FAIL default: palantarr's signer takes $ref"; fail=1; }
done

installer() { helm template p "$APP" --set server.kubernetesInstaller.enabled=true -s templates/rbac.yaml "$@" 2>&1; }
i="$(installer)"
has "$i" '[\"ghcr.io/palantarr/images/\"].exists(' "installer: its plugin images aren't from image.registry by default"
i="$(installer --set 'server.kubernetesInstaller.trustedRegistries[0]=registry.example/plugins/')"
has "$i" '[\"registry.example/plugins/\"].exists(' "installer: its trusted registries aren't the ones given"
has "$(installer --set image.registry=)" 'trustedRegistries' "installer: renders trusting no registry"

[ "$fail" = 0 ] && echo "ok   the signature policy: every image checked, none uncovered; the installer's registries"
exit "$fail"
}
