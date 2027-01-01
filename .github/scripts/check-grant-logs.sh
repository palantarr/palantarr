#!/usr/bin/env bash
# A grant's token is its whole permission, so it's in no log: the web pod's
# nginx behind Compose's auth proxy, each asked for every login-free path
# that carries a token, answered and not, and neither's log says the token.
{
set -u
cd "$(dirname "$0")/../.."
image="$(sed -n 's/^FROM //p' web/Dockerfile | head -1)"
net="palantarr-grant-logs-$$"
trap 'docker rm -fv "$net-server" "$net-web" "$net-proxy" >/dev/null 2>&1; docker network rm "$net" >/dev/null 2>&1' EXIT
# The server's own list of them, so a new one is asked for too.
# Whichever file of the server's routes them.
mapfile -t paths < <(git grep -hoE 'route\("/api/v1/[^"]*\{token\}' -- 'crates/server/src/*.rs' | sed 's/^route(//' | tr -d '"' | sed 's/{token}$//' | sort -u)
[ "${#paths[@]}" -ge 2 ] || { echo "FAIL the server's paths with a token aren't found: ${paths[*]}"; exit 1; }

docker network create "$net" >/dev/null || exit 1
# It outlives its nginx, so that once stopped it refuses at once. The login
# is never asked here; its name has to be known.
MSYS_NO_PATHCONV=1 docker run -d --name "$net-web" --network "$net" --network-alias web --network-alias oauth2-proxy \
  -e PALANTARR_SERVER_URL=http://127.0.0.1:8091 -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS= \
  -e PALANTARR_APP_LOGIN=false -e PALANTARR_APP_LOGIN_ISSUER= -e PALANTARR_APP_LOGIN_CLIENT_ID= \
  -e PALANTARR_APP_LOGIN_PER_DEVICE=false -e PALANTARR_APP_LOGIN_SCOPE= \
  -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" "$image" \
  sh -c '/docker-entrypoint.sh nginx -g "daemon off;"; sleep 600' >/dev/null || exit 1
# The server's stand-in, beside it.
docker run -d --name "$net-server" --network "container:$net-web" -e HTTP_PORT=8091 \
  mendhak/http-https-echo:35@sha256:440ca6b810bc04606aac700e461caca5543eaa882c4e0af96a33424d05a23592 >/dev/null || exit 1
MSYS_NO_PATHCONV=1 docker run -d --name "$net-proxy" --network "$net" -p 127.0.0.1::8080 -e 'PALANTARR_BASIC_AUTH_PATHS=(?!)' \
  -v "$PWD/deploy/docker/auth/nginx.conf:/etc/nginx/templates/default.conf.template:ro" "$image" >/dev/null || exit 1
at="http://127.0.0.1:$(docker port "$net-proxy" 8080 | head -1 | sed 's/.*://')"
for _ in $(seq 1 40); do curl -fs "$at${paths[0]}up" | grep -q '"path"' && break; sleep 0.5; done

fail=0
token="marked-$$-token"
# ask <status wanted> <path> [curl args]
ask() {
  local want="$1" path="$2" got; shift 2
  got="$(curl -s --path-as-is -o /dev/null -w '%{http_code}' "$@" "$at$path")"
  [ "$got" = "$want" ] || { echo "FAIL $path answered $got, not $want"; fail=1; }
}
for path in "${paths[@]}"; do
  ask 200 "$path$token"
  ask 200 "$path$token/part-1.ts?of=$token" -H "Referer: http://127.0.0.1$path$token/list"
  # Written otherwise, the same path to nginx.
  ask 200 "/${path/api/%61pi}$token"
  ask 404 "/p/kiosk$path$token"
  ask 400 "${path}x/../$token"
done
# The server gone, then the web app: an error nginx logs says the request too.
docker rm -fv "$net-server" >/dev/null
for path in "${paths[@]}"; do ask 502 "$path$token"; done
docker exec "$net-web" nginx -s stop 2>/dev/null
for path in "${paths[@]}"; do ask 502 "$path$token"; done

for of in web proxy; do
  log="$(docker logs "$net-$of" 2>&1)"
  if grep -qF "$token" <<<"$log"; then
    echo "FAIL the $of's log says a grant's token:"; grep -F "$token" <<<"$log" | head -5; fail=1
  fi
  for path in "${paths[@]}"; do
    # What was asked for is still there, and what came of it.
    for status in 200 502; do
      grep -F "$path" <<<"$log" | grep -q "$status" || { echo "FAIL the $of's log lacks a request of $path answered $status"; fail=1; }
    done
  done
done
[ "$fail" = 0 ] && echo "ok   no log says a grant's token (${paths[*]})"
exit "$fail"
}
