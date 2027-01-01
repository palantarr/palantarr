#!/usr/bin/env bash
# The chart's login URLs follow the address people reach palantarr at: from
# the host by default, or ingress.publicUrl when that's set (another port, a
# path). Renders the chart both ways and checks every URL the login builds.
{
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHART="$HERE/deploy/helm/palantarr"
VALUES="$CHART/ci/minikube-values.yaml"
fail=0

expect() { # <rendered> <base>
  local out="$1" base="$2"
  for want in \
    "--redirect-url=$base/oauth2/callback" \
    "\"issuerURL\":\"$base/dex\"" \
    "\"loginURL\":\"$base/dex/auth\"" \
    "issuer: $base/dex" \
    "auth-signin: \"$base/oauth2/start?rd=\$escaped_request_uri\"" \
    "- $base/oauth2/callback"; do
    if ! grep -qF -- "$want" <<<"$out"; then
      echo "missing: $want" >&2
      fail=1
    fi
  done
}

expect "$(helm template palantarr "$CHART" -f "$VALUES")" "http://palantarr.localhost"
expect "$(helm template palantarr "$CHART" -f "$VALUES" --set ingress.publicUrl=http://palantarr.localhost:8080/)" \
  "http://palantarr.localhost:8080"

# Plugins register only from the release's namespace unless told otherwise.
allowed() { helm template palantarr "$CHART" -n media "$@" | grep -A1 "name: PALANTARR_PLUGIN_ALLOWED_HOSTS" | tail -1; }
[[ "$(allowed)" == *'".media.svc"'* ]] || { echo "plugins may register from anywhere by default" >&2; fail=1; }
[[ "$(allowed --set "server.pluginAllowedHosts={a.example,.b.example}")" == *'"a.example,.b.example"'* ]]   || { echo "server.pluginAllowedHosts isn't passed on" >&2; fail=1; }

# The login trusts only verified emails, Dex's too: an account of a
# connector with open sign-up mustn't claim an admin's address.
if helm template palantarr "$CHART" -f "$VALUES" | grep -qE -- "--insecure-oidc-allow-unverified-email|insecureAllowUnverifiedEmail"; then
  echo "the login trusts unverified emails" >&2
  fail=1
fi
# Who may sign in is auth.emailDomains, with Dex or another provider.
domains="$(helm template palantarr "$CHART" -f "$VALUES" --set 'auth.emailDomains={example.org}' | grep -F -- "--email-domain=")"
if [ "$domains" != "            - --email-domain=example.org" ]; then
  echo "auth.emailDomains isn't who may sign in with Dex: $domains" >&2
  fail=1
fi
# A plugin's pod goes before its next starts: one id has one key, and two
# pods behind one Service would answer the server with different ones.
unrecreated() { # plugin Deployments that may start a pod before stopping one, and how many there are
  awk '/^---/ { check(); doc = "" } { doc = doc "\n" $0 } END { check(); print bad + 0, n + 0 }
       function check() {
         if (doc ~ /\nkind: Deployment/ && doc ~ /component: plugin\n/) { n++; if (doc !~ /\n      maxSurge: 0\n/) bad++ }
       }'
}
for counted in "$(helm template palantarr "$CHART" -f "$VALUES" | unrecreated)" \
  "$(helm template notes "$HERE/deploy/helm/palantarr-plugin" -f "$HERE/plugins/library/values.yaml" \
    --set serverUrl=http://s:8081 | unrecreated)"; do
  read -r bad all <<<"$counted"
  if [ "$all" = 0 ] || [ "$bad" != 0 ]; then
    echo "plugin Deployments: $all, $bad of them not recreated" >&2
    fail=1
  fi
done
[ "$fail" = 0 ] && echo "the login's URLs follow the public address; plugins register from the namespace; only verified emails; a plugin's pod goes before its next"
exit "$fail"
}
