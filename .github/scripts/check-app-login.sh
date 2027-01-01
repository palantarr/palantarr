#!/usr/bin/env bash
# Several devices of one user behind the login Compose ships, its bundled
# Dex among it, with ID tokens lasting seconds: each renews past expiry, one
# is signed out without the other, and a removed user is refused
# (crates/device-login/tests/behind_login.rs). Uses the web and server
# images tagged $PALANTARR_TAG (`./palantarr.sh build server-wasm web`), in
# its own project, on its own port, and removes it afterwards.
#   bash .github/scripts/check-app-login.sh
{
set -euo pipefail
cd "$(dirname "$0")/../.."
work="$(mktemp -d)"
host_path() { cygpath -m "$1" 2>/dev/null || printf '%s' "$1"; }
export COMPOSE_PROJECT_NAME=palantarr-check-login COMPOSE_PROFILES=
export PALANTARR_TAG="${PALANTARR_TAG:-main}" PALANTARR_PORT="${PALANTARR_PORT:-18096}" PALANTARR_DEFAULT_PLUGINS=
url="http://localhost:$PALANTARR_PORT"
secret() { od -An -N16 -tx1 /dev/urandom | tr -d ' \n'; }
PALANTARR_AUTH_COOKIE_SECRET="$(secret)" PALANTARR_LOGIN_SECRET="$(secret)" PALANTARR_OIDC_CLIENT_SECRET="$(secret)"
export PALANTARR_AUTH_COOKIE_SECRET PALANTARR_LOGIN_SECRET PALANTARR_OIDC_CLIENT_SECRET
export PALANTARR_ADMINS=admin@example.com PALANTARR_AUTH_BEARER_TOKENS=true PALANTARR_PUBLIC_URL="$url" \
  PALANTARR_OIDC_ISSUER_URL="$url/dex" PALANTARR_OIDC_LOGIN_URL="$url/dex/auth" PALANTARR_LOGIN_SUBNET=172.31.254.0/28
export PALANTARR_TEST_LOGIN_URL="$url" PALANTARR_TEST_LOGIN_LASTS=5

# Dex's config as it ships, but for its address and how long a token lasts.
{ sed "s#http://localhost:8080#$url#" deploy/docker/auth/dex.yaml
  printf 'expiry: { idTokens: "%ss" }\n' "$PALANTARR_TEST_LOGIN_LASTS"; } >"$work/dex.yaml"
chmod 755 "$work" && chmod 644 "$work/dex.yaml"
printf 'services:\n  dex:\n    volumes: [{ type: bind, source: "%s", target: /etc/dex/config.yaml, read_only: true }]\n' \
  "$(host_path "$work/dex.yaml")" >"$work/dex.compose.yaml"
dc() { docker compose --env-file /dev/null -f compose.yaml -f compose.auth.yaml -f "$work/dex.compose.yaml" "$@"; }
trap 'dc down -v >/dev/null 2>&1; rm -rf "$work"' EXIT
dc down -v >/dev/null 2>&1

# Takes the account $1 out of Dex, as an admin does: its config, and a restart.
cat >"$work/remove.sh" <<REMOVE
set -e
awk -v who="\$1" '/^  - email: /{skip=(\$3==who)} /^[^ ]/{skip=0} !skip' "$work/dex.yaml" >"$work/less"
cat "$work/less" >"$work/dex.yaml"
docker restart "\$(docker ps -q -f label=com.docker.compose.project=$COMPOSE_PROJECT_NAME -f label=com.docker.compose.service=dex)" >/dev/null
for _ in \$(seq 1 40); do curl -fs -o /dev/null "$url/dex/healthz" && exit 0; sleep 0.5; done
exit 1
REMOVE
PALANTARR_TEST_LOGIN_REMOVE="$(host_path "$work/remove.sh")"
# This shell: on Windows, `bash` alone is another.
PALANTARR_TEST_LOGIN_SHELL="$(host_path "$BASH")"
export PALANTARR_TEST_LOGIN_REMOVE PALANTARR_TEST_LOGIN_SHELL

# The login's containers, and the web app and server behind it alone.
dc up -d --quiet-pull --wait auth-proxy dex || { dc logs --tail=40; echo "FAIL the login starts"; exit 1; }
live() { cargo test --locked -q -p palantarr-device-login --test behind_login -- --ignored --nocapture "$@"; }
if live --skip a_removed_user && live a_removed_user; then
  echo "ok   a user's devices stay signed in apart, and a removed user is refused"
else
  dc logs --tail=40 dex oauth2-proxy | grep -v "config static client" || true
  echo "FAIL the app's sign-in behind the bundled login"; exit 1
fi
exit
}
