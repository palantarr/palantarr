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
subjects="$(printf '%s\n' "$d" | sed -n 's/^ *subjectRegExp: "\(.*\)"$/\1/p' | sed 's/\\\\/\\/g')"
subject="$(head -n 1 <<<"$subjects")"
built="https://github.com/palantarr/palantarr/.github/workflows/images.yml@"
for ref in refs/heads/main refs/tags/v1.2.0 refs/tags/v10.20.30; do
  grep -qE -- "$subject" <<<"$built$ref" || { echo "FAIL default: palantarr's signer refuses $ref"; fail=1; }
done
for ref in refs/tags/vtest refs/tags/v1 refs/tags/v1.2.0/x refs/tags/v1.2.0-rc.1 refs/heads/main-x refs/heads/feature; do
  ! grep -qE -- "$subject" <<<"$built$ref" || { echo "FAIL default: palantarr's signer takes $ref"; fail=1; }
done

# Each plugin repository's images are its own build's, by palantarr's
# workflow at a commit; no other repository's, and no others of theirs.
commit=0123456789abcdef0123456789abcdef01234567
theirs="$(sed -n '2,$p' <<<"$subjects" | sort -u)"
[ "$(grep -c . <<<"$theirs")" = 1 ] || { echo "FAIL default: the plugin repositories' signers aren't one workflow's"; fail=1; }
grep -qE -- "$theirs" <<<"$built$commit" || { echo "FAIL default: the workflow at a commit is refused"; fail=1; }
for no in "$built"refs/heads/main "$built"main "$built${commit}0" "${built/images.yml/ci.yml}$commit" "${built/palantarr\/palantarr/palantarr\/other}$commit"; do
  ! grep -qE -- "$theirs" <<<"$no" || { echo "FAIL default: the plugin repositories' signer takes $no"; fail=1; }
done
signed="$(printf '%s\n' "$d" | grep -A 11 -- '- imageReferences:' | sed -nE 's/^ *- "(ghcr.*)"$/\1/p; s/^ *githubWorkflowRepository: "(.*)"$/\1/p' | paste -d' ' - -)"
want="$(node "$(dirname "${BASH_SOURCE[0]}")/lib/repositories.mjs" | sed -E 's|^(\S+) (\S+)$|ghcr.io/palantarr/\2/* \1|')"
[ "$signed" = "$want" ] || { echo "FAIL default: the images and whose build each is:"; diff <(echo "$want") <(echo "$signed"); fail=1; }

installer() { helm template p "$APP" --set server.kubernetesInstaller.enabled=true -s templates/rbac.yaml "$@" 2>&1; }
i="$(installer)"
has "$i" '[\"ghcr.io/palantarr/images/\",\"ghcr.io/palantarr/integrations/\",\"ghcr.io/palantarr/managers/\",\"ghcr.io/palantarr/players/\"].exists(' \
  "installer: its plugin images aren't from image.registry and where the trusted signers' are, by default"
i="$(installer --set image.registry=mirror.example/images --set 'admissionPolicy.trusted[0].images=registry.example/loose*')"
has "$i" '[\"mirror.example/images/\"].exists(' "installer: a pattern that isn't a whole folder's is trusted"
i="$(installer --set 'server.kubernetesInstaller.trustedRegistries[0]=registry.example/plugins/')"
has "$i" '[\"registry.example/plugins/\"].exists(' "installer: its trusted registries aren't the ones given"
has "$(installer --set image.registry= --set 'admissionPolicy.trusted=null')" 'trustedRegistries' "installer: renders trusting no registry"

[ "$fail" = 0 ] && echo "ok   the signature policy: every image checked, none uncovered; the installer's registries"
exit "$fail"
}
