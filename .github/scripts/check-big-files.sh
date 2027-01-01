#!/usr/bin/env bash
# A big file goes through the web pod's nginx, and Compose's auth proxy, as
# it's read: neither keeps what a slower reader hasn't taken yet, which in
# their memory (their /tmp is in it) had them killed, everyone's page with it.
{
set -u
cd "$(dirname "$0")/../.."
image="$(sed -n 's/^FROM //p' web/Dockerfile | head -1)"
net="palantarr-big-files-$$"
trap 'docker rm -fv "$net-server" "$net-web" "$net-proxy" >/dev/null 2>&1; docker network rm "$net" >/dev/null 2>&1' EXIT
docker network create "$net" >/dev/null || exit 1
# The server's stand-in: one file, whatever is asked for.
MSYS_NO_PATHCONV=1 docker run -d --name "$net-server" --network "$net" --network-alias server "$image" sh -c '
  truncate -s 2G /tmp/big
  echo "server { listen 8090; root /tmp; location / { try_files /big =404; } }" > /etc/nginx/conf.d/default.conf
  exec nginx -g "daemon off;"' >/dev/null || exit 1
# Each with the memory and the temporary folder the chart and Compose give it.
limits=(--memory 64m --memory-swap 64m --tmpfs /tmp:uid=101,gid=101 -p 127.0.0.1::8080)
MSYS_NO_PATHCONV=1 docker run -d --name "$net-web" --network "$net" --network-alias web --network-alias oauth2-proxy "${limits[@]}" \
  -e PALANTARR_SERVER_URL=http://server:8090 -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS= \
  -e PALANTARR_APP_LOGIN=false -e PALANTARR_APP_LOGIN_ISSUER= -e PALANTARR_APP_LOGIN_CLIENT_ID= \
  -e PALANTARR_APP_LOGIN_PER_DEVICE=false -e PALANTARR_APP_LOGIN_SCOPE= \
  -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" "$image" >/dev/null || exit 1
MSYS_NO_PATHCONV=1 docker run -d --name "$net-proxy" --network "$net" "${limits[@]}" -e 'PALANTARR_BASIC_AUTH_PATHS=(?!)' \
  -v "$PWD/deploy/docker/auth/nginx.conf:/etc/nginx/templates/default.conf.template:ro" "$image" >/dev/null || exit 1

fail=0
for of in web proxy; do
  at="http://127.0.0.1:$(docker port "$net-$of" 8080 | head -1 | sed 's/.*://')/api/v1/asset-grants/a"
  for _ in $(seq 1 40); do [ "$(curl -s -r 0-0 -o /dev/null -w '%{http_code}' "$at")" != 000 ] && break; sleep 0.5; done
  # Read slower than it's sent: for 8 seconds, of the minutes it would take.
  read -r status taken < <(curl -s --limit-rate 8M --max-time 8 -o /dev/null -w '%{http_code} %{size_download}\n' "$at" | tr -d '\r')
  held="$(MSYS_NO_PATHCONV=1 docker exec "$net-$of" du -sm /tmp 2>/dev/null | cut -f1)"
  if [ "$status" != 200 ] || [ "$taken" -lt 20000000 ]; then
    echo "FAIL the $of answered $status, and $taken bytes in 8 seconds"; fail=1
  fi
  if [ "$(docker inspect -f '{{.State.Running}}' "$net-$of")" != true ]; then
    echo "FAIL the $of ran out of memory passing a big file on"; fail=1
  elif [ "${held:-0}" -gt 8 ]; then
    echo "FAIL the $of keeps $held MB of a file its reader hasn't taken"; fail=1
  fi
done
[ "$fail" = 0 ] && echo "ok   a big file is passed on as it's read, by the web pod and the auth proxy"
exit "$fail"
}
