#!/usr/bin/env bash
# The password check the chart gives the web pod for auth.basicAuth.paths
# (templates/basic-auth.yaml), run in the web image's nginx against a fake
# login: a browser session or a checked password lets in, and the user passed
# on is the one that was checked.
{
set -u
cd "$(dirname "$0")/../.."
image="$(sed -n 's/^FROM //p' web/Dockerfile | head -1)"
values=deploy/helm/palantarr/ci/minikube-values.yaml
login=p-palantarr-oauth2-proxy.default.svc.cluster.local
dir="$(mktemp -d)"
# As docker sees it (Git Bash: the Windows path).
mnt="$(cd "$dir" && { pwd -W 2>/dev/null || pwd; })"
net="palantarr-basic-auth-$$"
trap 'docker rm -fv "$net-web" "$net-login" >/dev/null 2>&1; docker network rm "$net" >/dev/null 2>&1; rm -rf "$dir"' EXIT

rendered="$(helm template p deploy/helm/palantarr -f "$values" --show-only templates/basic-auth.yaml)" || exit 1
awk '/basic-auth.conf.template: \|/{on=1; next} on && /^[^ ]/{on=0} on && /^---/{on=0} on{sub(/^    /,""); print}' \
  <<<"$rendered" > "$dir/basic-auth.conf.template"
sed -n 's/^  htpasswd: "\(.*\)"$/\1/p' <<<"$rendered" > "$dir/htpasswd"
# The local stack's: admin@example.com / password.
[ -s "$dir/htpasswd" ] || { echo "FAIL no htpasswd in $values"; exit 1; }

# The login: signed in as signedin@example.com with one cookie, signed in
# without an email with another, otherwise not.
cat > "$dir/login.conf" <<'EOF'
server {
    listen 4180;
    location = /oauth2/auth {
        if ($http_cookie = "session=ok") {
            add_header X-Auth-Request-Email signedin@example.com always;
            add_header X-Auth-Request-Preferred-Username signedin always;
            return 202;
        }
        if ($http_cookie = "session=noemail") { return 202; }
        if ($http_cookie = "session=ok200") {
            add_header X-Auth-Request-Email signedin@example.com always;
            return 200;
        }
        return 401;
    }
}
EOF
docker network create "$net" >/dev/null || exit 1
MSYS_NO_PATHCONV=1 docker run -d --name "$net-login" --network "$net" --network-alias "$login" \
  -v "$mnt/login.conf:/etc/nginx/conf.d/default.conf:ro" "$image" >/dev/null || exit 1
MSYS_NO_PATHCONV=1 docker run -d --name "$net-web" --network "$net" -p 127.0.0.1::8081 \
  -v "$mnt/basic-auth.conf.template:/etc/nginx/templates/basic-auth.conf.template:ro" \
  -v "$mnt/htpasswd:/etc/palantarr/htpasswd:ro" "$image" >/dev/null || exit 1
port="$(docker port "$net-web" 8081 | head -1 | sed 's/.*://')"
for _ in $(seq 1 20); do curl -s -o /dev/null "http://127.0.0.1:$port/basic" && break; sleep 0.5; done

fail=0
# expect <what> <status> <user, or - for none> <challenge: yes|no> [curl args]
expect() {
  local what="$1" status="$2" user="$3" challenge="$4"; shift 4
  local h got_status got_user got_challenge=no
  h="$(curl -s -o /dev/null -D - "$@" "http://127.0.0.1:$port/basic" | tr -d '\r')"
  got_status="$(sed -n '1s/^HTTP[^ ]* \([0-9]*\).*/\1/p' <<<"$h")"
  got_user="$(sed -n 's/^[Xx]-[Aa]uth-[Rr]equest-[Ee]mail: //p' <<<"$h")"
  grep -qi '^www-authenticate: basic' <<<"$h" && got_challenge=yes
  if [ "$got_status" = "$status" ] && [ "${got_user:--}" = "$user" ] && [ "$got_challenge" = "$challenge" ]; then
    echo "ok   $what"
  else
    echo "FAIL $what: HTTP $got_status, user ${got_user:--}, challenge $got_challenge"; fail=1
  fi
}
expect "a password lets in, as its name" 200 admin@example.com no -u admin@example.com:password
expect "a wrong password is challenged" 401 - yes -u admin@example.com:wrong
expect "nothing is challenged" 401 - yes
expect "a browser session lets in, as its user" 200 signedin@example.com no -H "Cookie: session=ok"
expect "a session's user, not a Basic name beside it" 200 signedin@example.com no \
  -H "Cookie: session=ok" -u someone-else@example.com:x
expect "any 2xx from the login is a session, never the Basic name" 200 signedin@example.com no \
  -H "Cookie: session=ok200" -u someone-else@example.com:x
expect "a session without a user passes none on" 200 - no \
  -H "Cookie: session=noemail" -u someone-else@example.com:x
expect "a password lets in past a stale session" 200 admin@example.com no \
  -H "Cookie: session=stale" -u admin@example.com:password

# Guessing is slowed, per client (the address the ingress saw, last in
# X-Forwarded-For): a run of wrong passwords is refused past a burst, while
# another client still gets in.
# One curl for them all: one each can be slower than the rate allowed.
codes="$(curl -s -o /dev/null -w '%{http_code}\n' -u admin@example.com:wrong \
  -H 'X-Forwarded-For: 198.51.100.9, 203.0.113.7' "http://127.0.0.1:$port/basic?[1-80]")"
if grep -qx 429 <<<"$codes"; then echo "ok   guessing passwords is slowed"
else echo "FAIL eighty wrong passwords from one client, none refused"; fail=1; fi
expect "another client still gets in" 200 admin@example.com no \
  -H 'X-Forwarded-For: 203.0.113.8' -u admin@example.com:password
exit "$fail"
}
