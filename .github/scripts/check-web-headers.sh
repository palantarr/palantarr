#!/usr/bin/env bash
# The web pod's nginx sends its security headers on every page and file:
# serves web/ with its own template, in the image's nginx, and asks.
{
set -u
cd "$(dirname "$0")/../.."
image="$(sed -n 's/^FROM //p' web/Dockerfile | head -1)"
name="palantarr-web-headers-$$"
# App files as a deployment has them, one of them a way out of the folder.
apps="$(mktemp -d)"
head -c 300000 /dev/urandom > "$apps/palantarr_1.2.0_arm64.apk"
head -c 1000 /dev/urandom > "$apps/palantarr_1.2.0_x86_64.AppImage"
echo secret > "$apps/notes.txt"
chmod -R a+rX "$apps"
# Docker on Windows wants Windows' paths of this machine's.
from="$apps"; command -v cygpath >/dev/null && from="$(cygpath -m "$apps")"
# The server's stand-in echoes what reached it (beside nginx, port 8091).
MSYS_NO_PATHCONV=1 docker run -d --rm --name "$name" -p 127.0.0.1::8080 \
  -e PALANTARR_SERVER_URL=http://127.0.0.1:8091 -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS= \
  -e PALANTARR_APP_LOGIN=true -e PALANTARR_APP_LOGIN_ISSUER=https://login.example/dex -e PALANTARR_APP_LOGIN_CLIENT_ID=an-app \
  -e PALANTARR_APP_LOGIN_PER_DEVICE=false -e PALANTARR_APP_LOGIN_SCOPE= \
  -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" \
  -v "$from:/srv/palantarr/apps:ro" -v "$PWD/web/apps.sh:/apps.sh:ro" \
  -v "$PWD/web:/usr/share/nginx/html:ro" "$image" >/dev/null || exit 1
trap 'rm -rf "$apps"; docker stop "$name" "$name-echo" "$name-none" "$name-each" "$name-few1" "$name-few2" >/dev/null 2>&1' EXIT
docker run -d --rm --name "$name-echo" --network "container:$name" -e HTTP_PORT=8091 \
  mendhak/http-https-echo:35@sha256:440ca6b810bc04606aac700e461caca5543eaa882c4e0af96a33424d05a23592 >/dev/null || exit 1
port="$(docker port "$name" 8080 | head -1 | sed 's/.*://')"
for _ in $(seq 1 20); do curl -fs -o /dev/null "http://127.0.0.1:$port/healthz" && break; sleep 0.5; done
fail=0
for path in / /app.html /env.js /app.js /invite/reading /get/ /p/kiosk/ /p/kiosk/styles.css; do
  headers="$(curl -fsSI "http://127.0.0.1:$port$path" | tr -d '\r' | tr 'A-Z' 'a-z')"
  for want in "x-content-type-options: nosniff" "x-frame-options: deny" "frame-ancestors 'none'" \
              "object-src 'none'" "referrer-policy: strict-origin-when-cross-origin" \
              "connect-src 'self' https:;" "permissions-policy: camera=(), microphone=()"; do
    if [[ "$headers" == *"$want"* ]]; then :; else echo "FAIL $path lacks $want"; fail=1; fi
  done
  # Images over plain http are mixed content behind TLS, and a channel out.
  [[ "$headers" == *" http: "* || "$headers" == *" http:;"* ]] && { echo "FAIL $path allows http: in its policy"; fail=1; }
done
# The frame's ceiling: each frame's own policy (web/lib/frame-policy.js)
# narrows it, giving blob:/data: fetches, workers and wasm to viewers only.
frame="$(curl -fsSI "http://127.0.0.1:$port/frame.html" | tr -d '\r' | tr 'A-Z' 'a-z')"
for want in "connect-src 'self' https: blob: data:;" "media-src 'self' blob:;" "worker-src 'self' blob:;" "object-src 'none'" \
            "permissions-policy: camera=(), microphone=()" "frame-ancestors 'self'"; do
  [[ "$frame" == *"$want"* ]] || { echo "FAIL /frame.html lacks $want"; fail=1; }
done
# With threads it's the same document, sent with one header more.
sent() { curl -fsSI "http://127.0.0.1:$port$1" | tr -d '\r' | tr 'A-Z' 'a-z' | grep -v '^date:'; }
for at in "" /p/kiosk; do
  more="$(diff <(sent "$at/frame.html") <(sent "$at/frame-threads.html") | grep '^[<>]')"
  [ "$more" = "> document-isolation-policy: isolate-and-require-corp" ] \
    || { echo "FAIL $at/frame-threads.html differs from $at/frame.html by: $more"; fail=1; }
done
sent "/frame.html?/frame-threads.html" | grep -q document-isolation && { echo "FAIL a query gives /frame.html threads"; fail=1; }
[ "$fail" = 0 ] && echo "ok   security headers on every page and file"
# A frontend's own address (/p/<slug>, /f/<slug>) loads the app's files, not
# app.html in their place.
for portal in p f; do
  loc="$(curl -sI "http://127.0.0.1:$port/$portal/kiosk" | tr -d '\r' | sed -n "s/^[Ll]ocation: //p")"
  [[ "$loc" == */$portal/kiosk/ ]] || { echo "FAIL /$portal/kiosk goes to \"$loc\", not /$portal/kiosk/"; fail=1; }
  for file in styles.css lib/api.js vendor/gridstack/gridstack.min.css; do
    got="$(curl -fs "http://127.0.0.1:$port/$portal/kiosk/$file" | head -c 200)"
    want="$(head -c 200 "web/$file")"
    [ "$got" = "$want" ] || { echo "FAIL /$portal/kiosk/$file isn't web/$file"; fail=1; }
  done
  curl -fs "http://127.0.0.1:$port/$portal/kiosk/" | grep -q "<script type=\"module\" src=\"app.js\">" \
    || { echo "FAIL /$portal/kiosk/ isn't the app"; fail=1; }
done
[ "$fail" = 0 ] && echo "ok   a frontend's address loads the app's files"
# An invite's address is its page, whatever frontend it names, and beside it
# the server says what it is.
for path in /invite /invite/ /invite/reading /invite/reading/; do
  curl -fs "http://127.0.0.1:$port$path" | grep -q 'src="/invite/invite.js"' || { echo "FAIL $path isn't an invite's page"; fail=1; }
done
curl -fs "http://127.0.0.1:$port/invite/server.json" | grep -q '"palantarr-server"' \
  || { echo "FAIL /invite/server.json doesn't say what this is"; fail=1; }
[ "$fail" = 0 ] && echo "ok   an invite's address is its page"
# Where people get the app: its page, what's in the folder, and each file as
# it is, in parts too, saved under a name of its own.
MSYS_NO_PATHCONV=1 docker exec "$name" sh /apps.sh || fail=1
get="http://127.0.0.1:$port/get"
for _ in $(seq 1 40); do curl -fs "$get/files.json" | grep -q '"checking"' || break; sleep 0.5; done
curl -fsL "$get" | grep -q 'src="get.js"' || { echo "FAIL /get isn't the page to get the app from"; fail=1; }
sum="$(sha256sum <"$apps/palantarr_1.2.0_arm64.apk" | cut -d' ' -f1)"
curl -fs "$get/files.json" | grep -q "\"palantarr_1.2.0_arm64.apk\",.*\"$sum\"" || { echo "FAIL /get/files.json doesn't list the file"; fail=1; }
[ "$(curl -fs "$get/files/palantarr_1.2.0_arm64.apk" | sha256sum | cut -d' ' -f1)" = "$sum" ] || { echo "FAIL the file isn't the one listed"; fail=1; }
said="$(curl -fsSI "$get/files/palantarr_1.2.0_arm64.apk" | tr -d '\r' | tr 'A-Z' 'a-z')"
for want in "content-type: application/vnd.android.package-archive" 'content-disposition: attachment; filename="palantarr.apk"' \
            "x-content-type-options: nosniff" "content-length: 300000" "accept-ranges: bytes"; do
  [[ "$said" == *"$want"* ]] || { echo "FAIL the file lacks $want"; fail=1; }
done
[ "$(curl -s -r 100-199 -o /dev/null -w '%{http_code} %{size_download}' "$get/files/palantarr_1.2.0_arm64.apk")" = "206 100" ] \
  || { echo "FAIL a part of a file isn't given"; fail=1; }
curl -fsSI "$get/files/palantarr_1.2.0_x86_64.AppImage" | grep -qi 'content-type: application/vnd.appimage' || { echo "FAIL an AppImage's type"; fail=1; }
MSYS_NO_PATHCONV=1 docker exec "$name" sh -c 'mkdir /tmp/out && ln -s /etc/passwd /tmp/out/link.apk && echo x > "/tmp/out/a\"b.apk" && sh /apps.sh /tmp/out /tmp/out.json 2>/dev/null && while grep -q checking /tmp/out.json; do sleep 0.1; done && cat /tmp/out.json' \
  | grep -qx '{"files":\[\]}' || { echo "FAIL a link or an odd name is listed"; fail=1; }
for path in notes.txt none.apk .. ../files.json/x.apk %2e%2e%2fapps.apk ..%2f..%2f..%2fetc%2fpasswd none/x.apk; do
  got="$(curl -s --path-as-is -o /dev/null -w '%{http_code}' "$get/files/$path")"
  [[ "$got" = 404 || "$got" = 400 ]] || { echo "FAIL /get/files/$path answered $got"; fail=1; }
done
# Those the server fetches are asked of it, by nobody: how each stands, and
# its file.
for _ in $(seq 1 20); do curl -fs -o /dev/null "$get/clients.json" && break; sleep 0.5; done
for path in clients.json=clients clients/android=clients/android; do
  got="$(curl -s -H 'X-Auth-Request-Email: admin@example.com' -H 'X-Palantarr-Login: mine' "$get/${path%%=*}" | tr 'A-Z' 'a-z')"
  [[ "$got" == *"\"path\": \"/api/v1/public/${path#*=}\""* ]] || { echo "FAIL /get/${path%%=*} isn't the server's ${path#*=}"; fail=1; }
  [[ "$got" == *x-auth-request* || "$got" == *x-palantarr-login* ]] && { echo "FAIL /get/${path%%=*} passed a client's user headers on"; fail=1; }
done
[ "$fail" = 0 ] && echo "ok   the app's files are offered, and nothing else of their folder"
# The Ingress chose the route and its login by the path resolved: a path
# with a dot segment is refused, never passed on as written.
for path in /api/v1/public/../plugins /api/v1/asset-grants/x/../../plugins /api/v1/asset-grants/%2E%2e/plugins /api/v1/./x; do
  got="$(curl -s --path-as-is -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port$path")"
  [ "$got" = 400 ] || { echo "FAIL $path answered $got, not 400"; fail=1; }
done
# The login-free paths come through an Ingress with no login: a client's
# user headers never reach the server from them; elsewhere the login's do.
for _ in $(seq 1 20); do curl -fs -o /dev/null "http://127.0.0.1:$port/api/v1/x" && break; sleep 0.5; done
seen() { curl -s -H 'X-Auth-Request-Email: admin@example.com' -H 'X-Auth-Request-Preferred-Username: admin' \
  -H 'X-Auth-Request-Picture: https://pictures.example/admin.jpg' "http://127.0.0.1:$port$1" | tr 'A-Z' 'a-z'; }
for path in /api/v1/asset-grants/t /api/v1/session-grants/t /api/v1/public/frontends/s/bootstrap; do
  [[ "$(seen "$path")" == *x-auth-request* ]] && { echo "FAIL $path passed a client's user headers on"; fail=1; }
done
[[ "$(seen /api/v1/plugins)" == *'"x-auth-request-email": "admin@example.com"'* ]] \
  || { echo "FAIL /api/v1/plugins dropped the login's user headers"; fail=1; }
[[ "$(seen /api/v1/plugins)" == *'"x-auth-request-picture": "https://pictures.example/admin.jpg"'* ]] \
  || { echo "FAIL /api/v1/plugins dropped the login's picture"; fail=1; }
# A session's stream is passed on as the WebSocket it is, and nothing else is.
upgrades() { curl -s -H 'Connection: Upgrade' -H 'Upgrade: websocket' "http://127.0.0.1:$port$1" | tr 'A-Z' 'a-z'; }
[[ "$(upgrades /api/v1/session-grants/t)" == *'"upgrade": "websocket"'* ]] \
  || { echo "FAIL a session's stream isn't passed on as a WebSocket"; fail=1; }
[[ "$(upgrades /api/v1/plugins)" == *'"upgrade"'* ]] && { echo "FAIL /api/v1/plugins passes an upgrade on"; fail=1; }
[ "$fail" = 0 ] && echo "ok   login-free paths pass no user headers, and no path has a dot segment"
# Where the app signs in, and as which client: only where the login takes it.
said="$(curl -fs "http://127.0.0.1:$port/app-login")"
[ "$said" = '{"issuer":"https://login.example/dex","client_id":"an-app","scope":""}' ] \
  || { echo "FAIL /app-login says \"$said\""; fail=1; }
# A provider that keeps one login a user at a client: a client for each
# sign-in, and the scope that goes with it.
MSYS_NO_PATHCONV=1 docker run -d --rm --name "$name-each" -p 127.0.0.1::8080 -e PALANTARR_SERVER_URL=http://127.0.0.1:8091 \
  -e PALANTARR_APP_LOGIN=true -e PALANTARR_APP_LOGIN_ISSUER=https://login.example -e PALANTARR_APP_LOGIN_CLIENT_ID=an-app \
  -e PALANTARR_APP_LOGIN_PER_DEVICE=true -e PALANTARR_APP_LOGIN_SCOPE=for-an-app -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS=https://media.example.com:8443 \
  -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" -v "$PWD/web:/usr/share/nginx/html:ro" "$image" >/dev/null || exit 1
each="$(docker port "$name-each" 8080 | head -1 | sed 's/.*://')"
for _ in $(seq 1 20); do curl -fs -o /dev/null "http://127.0.0.1:$each/healthz" && break; sleep 0.5; done
told="$(for _ in $(seq 1 8); do curl -fs "http://127.0.0.1:$each/app-login"; echo; done)"
[ "$(grep -cxE '\{"issuer":"https://login.example","client_id":"an-app-[0-9a-f]{3}","scope":"for-an-app"\}' <<<"$told")" = 8 ] \
  && [ "$(sort -u <<<"$told" | wc -l)" -gt 4 ] || { echo "FAIL /app-login doesn't draw a client for each sign-in: $told"; fail=1; }
# As many digits as said, for a provider with fewer clients.
for digits in 1 2; do
  few="$(MSYS_NO_PATHCONV=1 docker run -d --rm --name "$name-few$digits" -p 127.0.0.1::8080 -e PALANTARR_SERVER_URL=http://127.0.0.1:8091 \
    -e PALANTARR_APP_LOGIN=true -e PALANTARR_APP_LOGIN_ISSUER=https://login.example -e PALANTARR_APP_LOGIN_CLIENT_ID=an-app \
    -e PALANTARR_APP_LOGIN_PER_DEVICE=$digits -e PALANTARR_APP_LOGIN_SCOPE=for-an-app -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS= \
    -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" "$image")" || exit 1
  at="$(docker port "$few" 8080 | head -1 | sed 's/.*://')"
  for _ in $(seq 1 20); do curl -fs -o /dev/null "http://127.0.0.1:$at/healthz" && break; sleep 0.5; done
  told="$(curl -fs "http://127.0.0.1:$at/app-login")"
  grep -qxE "\{\"issuer\":\"https://login.example\",\"client_id\":\"an-app-[0-9a-f]{$digits}\",\"scope\":\"for-an-app\"\}" <<<"$told" \
    || { echo "FAIL /app-login, $digits digits: $told"; fail=1; }
done
# The same one has an address of its own for media: its pages load media
# from there and nowhere else more, and there only grants are answered.
for page in / /frame.html; do
  headers="$(curl -fsSI "http://127.0.0.1:$each$page" | tr -d '\r')"
  for want in "media-src 'self' blob: https://media.example.com:8443;" " https://media.example.com:8443 wss://media.example.com:8443;"; do
    [[ "$headers" == *"$want"* ]] || { echo "FAIL $page may not load from the media address: no $want"; fail=1; }
  done
done
by_media() { curl -s -o /dev/null -w '%{http_code}' -H "Host: ${2:-media.example.com:8443}" "http://127.0.0.1:$each$1"; }
for path in / /app.js /env.js /app-login /get/ /get/clients.json /get/clients/android /healthz /api/v1/plugins /api/v1/asset-grants/; do
  got="$(by_media "$path")"
  [ "$got" = 404 ] || { echo "FAIL the media address answered $path with $got, not 404"; fail=1; }
done
# No server is beside this one: a grant gets as far as asking it.
for path in /api/v1/asset-grants/t /api/v1/session-grants/t; do
  got="$(by_media "$path")"
  [ "$got" = 502 ] || { echo "FAIL the media address answered a grant, $path, with $got, not 502"; fail=1; }
done
got="$(by_media /app.js media.example.com)"
[ "$got" = 200 ] || { echo "FAIL another port's address is taken for the media address"; fail=1; }
[ "$fail" = 0 ] && echo "ok   the media address serves grants alone, and the pages may load from it"
MSYS_NO_PATHCONV=1 docker run -d --rm --name "$name-none" -p 127.0.0.1::8080 -e PALANTARR_SERVER_URL=http://127.0.0.1:8091 \
  -e PALANTARR_VERSION=check -e PALANTARR_LOGIN_SECRET= -e PALANTARR_MEDIA_ADDRESS= -e PALANTARR_APP_LOGIN=false \
  -e PALANTARR_APP_LOGIN_ISSUER= -e PALANTARR_APP_LOGIN_CLIENT_ID= \
  -e PALANTARR_APP_LOGIN_PER_DEVICE=false -e PALANTARR_APP_LOGIN_SCOPE= \
  -v "$PWD/web/nginx.conf.template:/etc/nginx/templates/default.conf.template:ro" "$image" >/dev/null || exit 1
none="$(docker port "$name-none" 8080 | head -1 | sed 's/.*://')"
for _ in $(seq 1 20); do curl -fs -o /dev/null "http://127.0.0.1:$none/healthz" && break; sleep 0.5; done
got="$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$none/app-login")"
[ "$got" = 404 ] || { echo "FAIL /app-login answered $got with no login the app can use, not 404"; fail=1; }
[ "$fail" = 0 ] && echo "ok   the app is told where to sign in, only where it can"
exit "$fail"
}
