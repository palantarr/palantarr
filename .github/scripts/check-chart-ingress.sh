#!/usr/bin/env bash
# The chart wires the login for the ingress controller it's told: nginx by
# its annotations, Traefik by Middlewares that clear the user's headers
# before asking the login, a Gateway by HTTPRoute filters that do the same.
# Renders it each way and checks the wiring.
{
set -euo pipefail
# Git Bash would rewrite a path value like /reader as a Windows one.
export MSYS2_ARG_CONV_EXCL="auth.basicAuth.paths="

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHART="$HERE/deploy/helm/palantarr"
VALUES="$CHART/ci/minikube-values.yaml"
fail=0

has() { [[ $1 == *"$2"* ]] || { echo "missing ($3): $2" >&2; fail=1; }; }
lacks() { [[ $1 != *"$2"* ]] || { echo "unexpected ($3): $2" >&2; fail=1; }; }

nginx="$(helm template p "$CHART" -f "$VALUES" --set ingress.publicRoutes.enabled=true)"
has "$nginx" "nginx.ingress.kubernetes.io/auth-url:" nginx
# The login's user, picture included, replaces what a client sent.
has "$nginx" 'auth-response-headers: "X-Auth-Request-Email,X-Auth-Request-Preferred-Username,X-Auth-Request-Picture"' nginx
lacks "$nginx" "configuration-snippet" nginx
lacks "$nginx" "kind: Middleware" nginx
lacks "$nginx" "traefik.ingress.kubernetes.io/router.middlewares" nginx

traefik="$(helm template p "$CHART" -f "$VALUES" --set ingress.controller=traefik --set ingress.publicRoutes.enabled=true)"
ns=default
has "$traefik" "router.middlewares: \"$ns-p-palantarr-strip-user@kubernetescrd,$ns-p-palantarr-login@kubernetescrd\"" traefik
has "$traefik" "router.middlewares: \"$ns-p-palantarr-strip-user@kubernetescrd\"" "traefik public"
has "$traefik" 'address: "http://p-palantarr-oauth2-proxy.default.svc.cluster.local:4180/"' traefik
has "$traefik" 'X-Auth-Request-Preferred-Username: ""' traefik
has "$traefik" 'X-Auth-Request-Picture: ""' traefik
has "$traefik" "      - X-Auth-Request-Preferred-Username
      - X-Auth-Request-Picture" "traefik login"
lacks "$traefik" "nginx.ingress.kubernetes.io" traefik

# With TLS, browsers are told to keep to it (HSTS): Traefik by the chart's
# Middleware; ingress-nginx sends it itself for a TLS host.
lacks "$traefik" "stsSeconds" "traefik, no TLS"
tls=(--set 'ingress.tls[0].hosts[0]=palantarr.example' --set 'ingress.tls[0].secretName=tls')
has "$(helm template p "$CHART" -f "$VALUES" --set ingress.controller=traefik "${tls[@]}")" \
  "stsSeconds: 31536000" "traefik, TLS"

# Without the login, Traefik still clears the user's headers.
open="$(helm template p "$CHART" -f "$VALUES" --set ingress.controller=traefik --set auth.enabled=false)"
has "$open" "router.middlewares: \"$ns-p-palantarr-strip-user@kubernetescrd\"" "traefik, no login"
lacks "$open" "forwardAuth" "traefik, no login"

# nginx clears nothing (current ingress-nginx refuses snippets): its login's
# auth-url replaces the user's headers, and without one the server ignores
# them. So behind nginx, the server requires a user only with a login that
# sets it: the chart's or the cluster's own (auth.external.nginxAuthUrl).
for none in "server.requireAuth=true" "auth.external.traefikMiddlewares={their-login@kubernetescrd}"; do
  if refused="$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false --set "$none" 2>&1)"; then
    echo "nginx with no login to set the user rendered ($none)" >&2
    fail=1
  else
    has "$refused" "nginxAuthUrl" "nginx, no login, $none"
  fi
done
has "$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false --set server.requireAuth=true \
  --set ingress.enabled=false)" "PALANTARR_REQUIRE_AUTH" "another ingress's login"
theirs="$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false \
  --set auth.external.nginxAuthUrl=http://their-login/auth --set auth.external.nginxSigninUrl=https://their-login/start)"
lacks "$theirs" "configuration-snippet" "nginx, their login"
has "$theirs" 'nginx.ingress.kubernetes.io/auth-url: "http://their-login/auth"' "nginx, their login"
has "$theirs" 'nginx.ingress.kubernetes.io/auth-signin: "https://their-login/start"' "nginx, their login"
has "$theirs" 'auth-response-headers: "X-Auth-Request-Email,X-Auth-Request-Preferred-Username,X-Auth-Request-Picture"' "nginx, their login"
lacks "$theirs" "name: p-palantarr-oauth2-proxy" "nginx, their login"

# Paths for clients that can't follow the browser login (an e-reader): the
# ingress asks the web pod to check a username and password from a list, and
# passes the name on as the user, replacing what the client sent.
basic=(--set 'auth.basicAuth.paths={/reader}' --set 'auth.basicAuth.htpasswd=a@example.com:$2y$05$x')
check='http://p-palantarr-web.default.svc.cluster.local:8081/basic'
n="$(helm template p "$CHART" -f "$VALUES" "${basic[@]}")"
has "$n" "name: p-palantarr-basic" "nginx basic"
has "$n" "nginx.ingress.kubernetes.io/auth-url: \"$check\"" "nginx basic"
has "$n" 'auth-response-headers: "X-Auth-Request-Email,X-Auth-Request-Preferred-Username,X-Auth-Request-Picture,Authorization"' "nginx basic"
has "$n" "path: /reader" "nginx basic"
has "$n" "auth_basic_user_file /etc/palantarr/htpasswd;" "nginx basic"
has "$n" "mountPath: /etc/palantarr/htpasswd, subPath: htpasswd" "nginx basic"
has "$n" "- { port: 8081, protocol: TCP }" "nginx basic"
has "$n" "satisfy any;" "nginx basic"
has "$n" "proxy_pass http://p-palantarr-oauth2-proxy.default.svc.cluster.local:4180/oauth2/auth;" "nginx basic"
lacks "$n" "configuration-snippet" "nginx basic"
t="$(helm template p "$CHART" -f "$VALUES" --set ingress.controller=traefik "${basic[@]}")"
has "$t" "router.middlewares: \"$ns-p-palantarr-strip-user@kubernetescrd,$ns-p-palantarr-basic@kubernetescrd\"" "traefik basic"
has "$t" "address: \"$check\"" "traefik basic"
# A password list holds bcrypt hashes only: plain, crypt, SHA-1 and apr1-MD5
# are refused.
for weak in 'a@example.com:password' 'a@example.com:{SHA}W6ph5Mm5Pz8GgiULbPgzG37mj9g=' \
  'a@example.com:$apr1$x$y' 'a@example.com:abJnggxhB/yWI' 'a@example.com:$2y$05$x
b@example.com:$apr1$x$y'; do
  if refused="$(helm template p "$CHART" -f "$VALUES" --set 'auth.basicAuth.paths={/reader}' \
    --set-string "auth.basicAuth.htpasswd=$weak" 2>&1)"; then
    echo "a weak password hash rendered: $weak" >&2
    fail=1
  else
    has "$refused" "bcrypt" "weak hash, $weak"
  fi
done
none="$(helm template p "$CHART" -f "$VALUES" --set auth.basicAuth.paths=null)"
lacks "$none" "basic-auth" "no basic paths"

# Behind any login, the server needs its admins named: else whoever signed
# in first would be admin. The render refuses without them.
for login in auth.enabled=true server.requireAuth=true,ingress.enabled=false auth.external.nginxAuthUrl=http://their-login/auth; do
  if refused="$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false --set "$login" \
    --set server.admins=null 2>&1)"; then
    echo "a login ($login) rendered without admins" >&2
    fail=1
  else
    has "$refused" "server.admins" "no admins, $login"
  fi
done
lacks "$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false --set server.admins=null)" \
  "PALANTARR_ADMINS" "no login, no admins"

# Behind any login, the server and the web pod read the one login secret
# (the bootstrap Job makes it): the web pod sends it beside the user's
# headers, and the server takes them only with it. Without one, neither.
login_env='- name: PALANTARR_LOGIN_SECRET
              valueFrom: { secretKeyRef: { name: p-palantarr-login, key: login-secret } }'
for login in auth.enabled=true server.requireAuth=true,ingress.enabled=false auth.external.nginxAuthUrl=http://their-login/auth; do
  r="$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false --set "$login")"
  [ "$(printf '%s\n' "$r" | grep -cF -- "- name: PALANTARR_LOGIN_SECRET")" = 2 ] \
    || { echo "a login ($login): the server and the web pod don't both read the login secret" >&2; fail=1; }
  has "$r" "$login_env" "login secret, $login"
  has "$r" "- login-secret?KEPT" "login secret made, $login"
done
lacks "$(helm template p "$CHART" -f "$VALUES" --set auth.enabled=false)" "PALANTARR_LOGIN_SECRET" "no login, no secret"

# Behind a Gateway API implementation: HTTPRoutes, no Ingresses. The user's
# headers are removed first, then the ExternalAuth filter asks oauth2-proxy's
# root and copies the user from its answer.
GW="$CHART/ci/gateway-values.yaml"
gw="$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set ingress.publicRoutes.enabled=true)"
lacks "$gw" "kind: Ingress" gateway
lacks "$gw" "nginx.ingress.kubernetes.io" gateway
lacks "$gw" "kind: Middleware" gateway
has "$gw" "kind: HTTPRoute" gateway
has "$gw" '- {"name":"public","namespace":"gateway-system"}' "gateway parentRefs"
has "$gw" 'hostnames: ["palantarr.localhost"]' gateway
main="$(printf '%s\n' "$gw" | awk '/^        - path: \{ type: PathPrefix, value: \/ \}/{p=1} p&&/^    - /{exit} p')"
has "$main" "remove: [X-Auth-Request-Email, X-Auth-Request-Preferred-Username, X-Auth-Request-Picture, X-Auth-Request-User, X-Auth-Request-Groups, X-Auth-Request-Access-Token]" "gateway strip"
has "$main" "type: ExternalAuth" "gateway login"
has "$main" "backendRef: { name: p-palantarr-oauth2-proxy, port: 4180 }" "gateway login"
has "$main" "allowedHeaders: [Cookie]" "gateway login"
has "$main" "allowedResponseHeaders: [X-Auth-Request-Email, X-Auth-Request-Preferred-Username, X-Auth-Request-Picture]" "gateway login"
strip_at="$(printf '%s\n' "$main" | grep -n "type: RequestHeaderModifier" | head -1 | cut -d: -f1)"
login_at="$(printf '%s\n' "$main" | grep -n "type: ExternalAuth" | head -1 | cut -d: -f1)"
[ -n "$strip_at" ] && [ -n "$login_at" ] && [ "$strip_at" -lt "$login_at" ] \
  || { echo "gateway: the user's headers aren't removed before the login" >&2; fail=1; }
# The login asked once: the login's own paths, the grant URLs and the
# public routes go without it (stripped all the same).
[ "$(printf '%s\n' "$gw" | grep -c "type: ExternalAuth")" = 1 ] \
  || { echo "gateway: a route other than / asks the login" >&2; fail=1; }
[ "$(printf '%s\n' "$gw" | grep -c "type: RequestHeaderModifier")" = 4 ] \
  || { echo "gateway: a route to the web pod keeps the user's headers" >&2; fail=1; }
for path in /oauth2 /dex /api/v1/asset-grants /api/v1/session-grants /p /api/v1/public; do
  has "$gw" "- path: { type: PathPrefix, value: $path }" "gateway $path"
done
has "$gw" '"kubernetes.io/metadata.name":"gateway-system"' "gateway NetworkPolicy"
# The Gateway's proxies only: none of the default (ingress-nginx's) labels kept.
has "$gw" '"podSelector":{"matchLabels":{"gateway.networking.k8s.io/gateway-name":"public"}}' "gateway NetworkPolicy"
lacks "$gw" "Strict-Transport-Security" "gateway, plain HTTP"
has "$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set ingress.publicUrl=https://palantarr.example)" \
  "set: [{ name: Strict-Transport-Security, value: max-age=31536000 }]" "gateway, HTTPS"
has "$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set ingress.gateway.timeouts.request=300s)" \
  "timeouts: {\"request\":\"300s\"}" "gateway timeouts"
# A session's stream is open for as long as the session: never cut by them.
stream="$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set ingress.gateway.timeouts.request=300s \
  | awk '/^    - name: session-grants$/{p=1; next} p&&/^    - /{exit} p')"
has "$stream" 'timeouts: {"request":"0s"}' "gateway, a session's stream"
lacks "$(printf '%s\n' "$gw" | awk '/^    - name: session-grants$/{p=1; next} p&&/^    - /{exit} p')" "timeouts:" "gateway, no timeouts set"
# Behind nginx it has an hour of silence, and isn't buffered, whatever the
# deployment's own annotations; its grant is all it needs.
stream="$(helm template p "$CHART" -f "$VALUES" --set ingress.controller=nginx \
  --set 'ingress.annotations.nginx\.ingress\.kubernetes\.io/proxy-read-timeout=5' --show-only templates/ingress.yaml \
  | awk '/^---/{doc=""} {doc=doc $0 "\n"} /path: \/api\/v1\/session-grants/{print doc}')"
has "$stream" 'nginx.ingress.kubernetes.io/proxy-read-timeout: "3600"' "nginx, a session's stream"
has "$stream" 'nginx.ingress.kubernetes.io/proxy-buffering: "off"' "nginx, a session's stream"
lacks "$stream" "auth-url" "nginx, a session's stream"
# The cluster's own login, as HTTPRoute filters, in place of the chart's.
theirs="$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set auth.enabled=false \
  --set 'auth.external.gatewayFilters[0].type=ExtensionRef' \
  --set 'auth.external.gatewayFilters[0].extensionRef.group=auth.example' \
  --set 'auth.external.gatewayFilters[0].extensionRef.kind=Login' \
  --set 'auth.external.gatewayFilters[0].extensionRef.name=their-login')"
has "$theirs" '"name":"their-login"' "gateway, their login"
lacks "$theirs" "type: ExternalAuth" "gateway, their login"
lacks "$theirs" "p-palantarr-oauth2-proxy" "gateway, their login"
has "$theirs" "PALANTARR_REQUIRE_AUTH" "gateway, their login"
# Each rule named, so a policy can attach to one (sectionName).
for rule in app oauth2 dex asset-grants session-grants public; do
  has "$gw" "    - name: $rule
      matches:" "gateway rule $rule"
done
# The login as a policy of the Gateway's own on the rule named app: no
# login filter there, and no strip (a route filter runs after such a policy
# and would remove the login's user): the Gateway removes them before it.
# The login's own paths and the grant URLs are as before.
policy="$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set ingress.gateway.loginPolicy=true)"
app="$(printf '%s\n' "$policy" | awk '/^    - name: app$/{p=1; next} p&&/^    - /{exit} p')"
has "$app" "- path: { type: PathPrefix, value: / }" "gateway login policy"
lacks "$app" "type: ExternalAuth" "gateway login policy"
lacks "$app" "type: RequestHeaderModifier" "gateway login policy"
has "$policy" "- path: { type: PathPrefix, value: /oauth2 }" "gateway login policy"
has "$policy" "PALANTARR_REQUIRE_AUTH" "gateway login policy"
[ "$(printf '%s\n' "$policy" | grep -c "type: RequestHeaderModifier")" = 2 ] \
  || { echo "gateway login policy: the grant URLs keep the user's headers" >&2; fail=1; }
has "$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set auth.enabled=false --set server.requireAuth=true \
  --set ingress.gateway.loginPolicy=true)" "PALANTARR_REQUIRE_AUTH" "gateway, their login policy"
# Refused: no Gateway to attach to; a user required with no login to set it
# (every request would be refused); password paths (Gateway API can't clear
# the password after the check).
for bad in "ingress.gateway.parentRefs=null:parentRefs" \
  "auth.enabled=false,server.requireAuth=true:gatewayFilters" \
  "auth.basicAuth.paths={/reader},auth.basicAuth.htpasswd=a@example.com:\$2y\$05\$x:basicAuth"; do
  if refused="$(helm template p "$CHART" -f "$VALUES" -f "$GW" --set "${bad%:*}" 2>&1)"; then
    echo "gateway rendered with ${bad%:*}" >&2
    fail=1
  else
    has "$refused" "${bad##*:}" "gateway refused, ${bad%:*}"
  fi
done

# oauth2-proxy answers with the user from its alpha config (set-xauthrequest
# can't name a claim): the picture from the provider's `picture` claim. The
# config is files/oauth2-proxy.yaml, Compose's too, with the chart's provider.
o2p="$(helm template p "$CHART" -f "$VALUES" --show-only templates/oauth2-proxy.yaml)"
has "$o2p" "--alpha-config=/etc/oauth2-proxy/config/alpha.yaml" oauth2-proxy
lacks "$o2p" "--set-xauthrequest" oauth2-proxy
for h in Email:email Preferred-Username:preferred_username Picture:picture; do
  has "$o2p" "{\"name\":\"X-Auth-Request-${h%%:*}\",\"values\":[{\"claimSource\":{\"claim\":\"${h##*:}\"}}]}" "oauth2-proxy ${h%%:*}"
done
has "$o2p" "\"additionalClaims\":[\"picture\"]" oauth2-proxy
has "$o2p" "\"clientID\":\"\${PALANTARR_OIDC_CLIENT_ID}\"" oauth2-proxy
has "$o2p" "- name: PALANTARR_OIDC_CLIENT_ID" oauth2-proxy
has "$o2p" "\"clientSecretFile\":\"/etc/oauth2-proxy/client/client-secret\"" oauth2-proxy
has "$o2p" "\"issuerURL\":\"http://palantarr.localhost/dex\"" "oauth2-proxy, Dex"
lacks "$o2p" "PALANTARR_OIDC_ISSUER_URL" "oauth2-proxy, none of Compose's provider"
# X-Forwarded-* taken only from what's in front: as said, and with no
# NetworkPolicy to hold others off, it must be.
two="$(helm template p "$CHART" -f "$VALUES" --show-only templates/oauth2-proxy.yaml \
  --set "auth.oauth2Proxy.trustedProxies={10.42.0.0/16,fd00::/64}")"
has "$two" "- --trusted-proxy-ip=10.42.0.0/16" "oauth2-proxy, trusted proxies"
has "$two" "- --trusted-proxy-ip=fd00::/64" "oauth2-proxy, trusted proxies"
if refused="$(helm template p "$CHART" -f "$VALUES" --set networkPolicy.enabled=false 2>&1)"; then
  echo "oauth2-proxy rendered trusting every address" >&2
  fail=1
else
  has "$refused" "auth.oauth2Proxy.trustedProxies" "oauth2-proxy, no trusted proxies"
fi
# The app's sign-in: where to and as which client, from the web pod at
# /app-login, a path with no login in front whichever the controller. Not
# there unless the proxy takes the app's tokens: bearers on, its client one
# of the audiences.
for c in nginx traefik gateway; do
  with=(--set "ingress.controller=$c")
  [ "$c" = gateway ] && with=(-f "$GW")
  app="$(helm template p "$CHART" -f "$VALUES" "${with[@]}")"
  has "$app" '- { name: PALANTARR_APP_LOGIN_ISSUER, value: "http://palantarr.localhost/dex" }' "app login, $c"
  has "$app" '- { name: PALANTARR_APP_LOGIN_CLIENT_ID, value: "palantarr-app" }' "app login, $c"
  # Dex makes a client for each sign-in as it starts.
  has "$app" '{{ tmpl.Inline (file.Read "/etc/dex/app-clients.tmpl") }}' "app login, $c, Dex"
  has "$app" "  app-clients.tmpl: |" "app login, $c, Dex"
  has "$app" '- { name: PALANTARR_APP_LOGIN_PER_DEVICE, value: "true" }' "app login, $c, a client each"
  has "$app" '- { name: PALANTARR_APP_LOGIN_SCOPE, value: "audience:server:client_id:palantarr-app" }' "app login, $c, a client each"
  [ "$c" = gateway ] && open_path="- path: { type: Exact, value: /app-login }" || open_path="- path: /app-login
            pathType: Exact"
  has "$app" "$open_path" "app login, $c"
  for off in auth.bearerTokens.enabled=false 'auth.bearerTokens.audiences={palantarr-cli}' auth.enabled=false; do
    off_with=("${with[@]}" --set "$off")
    lacks "$(helm template p "$CHART" -f "$VALUES" "${off_with[@]}")" "app-login" "no app login, $c, $off"
    lacks "$(helm template p "$CHART" -f "$VALUES" "${off_with[@]}")" "PALANTARR_APP_LOGIN" "no app login, $c, $off"
  done
done
lacks "$(printf '%s\n' "$nginx" | awk '/^kind: Ingress/{login=0} /auth-url:/{login=1} /path: \/app-login/&&login{print "behind the login"}')" \
  "behind the login" "app login, nginx"

# Behind a login of the cluster's own that takes the app's tokens
# (auth.external.appLogin), the same is told, and that one path opens, no
# other: everything else still goes by their login.
theirs() { # <controller> [helm args...]: the chart behind their login.
  local c="$1"; shift
  case "$c" in
    nginx) set -- --set ingress.controller=nginx --set auth.external.nginxAuthUrl=http://their-login/auth "$@" ;;
    traefik) set -- --set ingress.controller=traefik --set "auth.external.traefikMiddlewares={their-login@kubernetescrd}" "$@" ;;
    gateway) set -- -f "$GW" --set 'auth.external.gatewayFilters[0].type=ExtensionRef' --set 'auth.external.gatewayFilters[0].extensionRef.name=their-login' "$@" ;;
  esac
  helm template p "$CHART" -f "$VALUES" --set auth.enabled=false "$@"
}
on=(--set auth.external.appLogin.issuerUrl=https://login.example/dex)
for c in nginx traefik gateway; do
  without="$(theirs "$c")"
  lacks "$without" "app-login" "their login, $c, no app login"
  lacks "$without" "PALANTARR_APP_LOGIN" "their login, $c, no app login"
  app="$(theirs "$c" "${on[@]}")"
  has "$app" '- { name: PALANTARR_APP_LOGIN_ISSUER, value: "https://login.example/dex" }' "their login, $c"
  has "$app" '- { name: PALANTARR_APP_LOGIN_CLIENT_ID, value: "palantarr-app" }' "their login, $c"
  has "$app" '- { name: PALANTARR_APP_LOGIN_PER_DEVICE, value: "false" }' "their login, $c"
  has "$app" '- { name: PALANTARR_APP_LOGIN_SCOPE, value: "" }' "their login, $c"
  has "$app" "their-login" "their login, $c, the rest"
  added="$(diff <(printf '%s\n' "$without") <(printf '%s\n' "$app") || true)"
  [ "$(grep -cE '^> .*path: ' <<<"$added")" = 1 ] && grep -qE '^> .*path: .*/app-login' <<<"$added" \
    || { echo "their login, $c: more than /app-login is opened, or not that" >&2; fail=1; }
  lacks "$added" "
< " "their login, $c: what was there is changed"
done
# A browser's user headers are cleared on that path too, and it has no login.
alone="$(theirs traefik "${on[@]}" | awk 'BEGIN{RS="\n---"} /name: p-palantarr-app-login/')"
has "$alone" "router.middlewares: \"$ns-p-palantarr-strip-user@kubernetescrd\"" "their login, traefik, /app-login alone"
has "$alone" "pathType: Exact" "their login, traefik, /app-login alone"
lacks "$(theirs nginx "${on[@]}" | awk 'BEGIN{RS="\n---"} /name: p-palantarr-app-login/')" "auth-url" "their login, nginx, /app-login alone"
# A provider that keeps one login a user at a client: one drawn each time.
each="$(theirs traefik "${on[@]}" --set auth.external.appLogin.perDevice=1 --set auth.external.appLogin.scope=groups)"
has "$each" '- { name: PALANTARR_APP_LOGIN_PER_DEVICE, value: "1" }' "their login, a client each"
has "$each" '- { name: PALANTARR_APP_LOGIN_SCOPE, value: "audience:server:client_id:palantarr-app groups" }' "their login, a client each"
# Refused: with no login of theirs in front, beside the chart's own, or more
# clients than can be drawn.
for bad in "auth.enabled=false" "auth.enabled=true" \
  "auth.enabled=false,auth.external.nginxAuthUrl=http://their-login/auth,auth.external.appLogin.perDevice=4"; do
  if refused="$(helm template p "$CHART" -f "$VALUES" "${on[@]}" --set "$bad" 2>&1)"; then
    echo "an app login of theirs rendered with $bad" >&2
    fail=1
  else
    has "$refused" "auth.external.appLogin" "app login refused, $bad"
  fi
done

# An invite's page is read before signing in, whichever the controller; no
# login, no exemption needed.
for c in nginx traefik gateway; do
  with=(--set "ingress.controller=$c")
  [ "$c" = gateway ] && with=(-f "$GW")
  [ "$c" = gateway ] && open_path="- path: { type: PathPrefix, value: /invite }" || open_path="- path: /invite
            pathType: Prefix"
  has "$(helm template p "$CHART" -f "$VALUES" "${with[@]}" --set auth.bearerTokens.enabled=false)" "$open_path" "invites, $c"
  lacks "$(helm template p "$CHART" -f "$VALUES" "${with[@]}" --set auth.enabled=false)" "/invite" "invites, $c, no login"
done
lacks "$(printf '%s\n' "$nginx" | awk '/^kind: Ingress/{login=0} /auth-url:/{login=1} /path: \/invite/&&login{print "behind the login"}')" \
  "behind the login" "invites, nginx"

# So is where people get the app, its files from a claim of the deployment's,
# read-only; with none, no volume.
for c in nginx traefik gateway; do
  with=(--set "ingress.controller=$c")
  [ "$c" = gateway ] && with=(-f "$GW")
  [ "$c" = gateway ] && open_path="- path: { type: PathPrefix, value: /get }" || open_path="- path: /get
            pathType: Prefix"
  has "$(helm template p "$CHART" -f "$VALUES" "${with[@]}")" "$open_path" "the app's files, $c"
done
lacks "$(printf '%s\n' "$nginx" | awk '/^kind: Ingress/{login=0} /auth-url:/{login=1} /path: \/get$/&&login{print "behind the login"}')" \
  "behind the login" "the app's files, nginx"
web="$(helm template p "$CHART" -f "$VALUES" --show-only templates/web.yaml)"
lacks "$web" "/srv/palantarr/apps" "no app files"
web="$(helm template p "$CHART" -f "$VALUES" --show-only templates/web.yaml --set web.apps.existingClaim=media --set web.apps.subPath=apps)"
has "$web" 'mountPath: /srv/palantarr/apps
              readOnly: true
              subPath: "apps"' "the app files' folder"
has "$web" 'persistentVolumeClaim: { claimName: "media", readOnly: true }' "the app files' claim"

# The server fetches none of them unless it's told which.
server="$(helm template p "$CHART" -f "$VALUES" --show-only templates/server.yaml)"
lacks "$server" "PALANTARR_CLIENT" "no app fetched"
server="$(helm template p "$CHART" -f "$VALUES" --show-only templates/server.yaml --set clients.android=true --set clients.macos=true \
  --set 'clients.from=https://files.example.com/v{version}')"
for on in ANDROID MACOS; do has "$server" "name: PALANTARR_CLIENT_${on}_ENABLED
              value: \"true\"" "the $on app fetched"; done
lacks "$server" "PALANTARR_CLIENT_LINUX" "the Linux app, not turned on"
has "$server" 'value: "https://files.example.com/v{version}"' "the apps' source"

# Another provider, by the alpha config's own provider fields.
gh="$(helm template p "$CHART" -f "$VALUES" --show-only templates/oauth2-proxy.yaml --set auth.dex.enabled=false \
  --set auth.oidc.issuerUrl=https://login.example --set auth.oidc.clientId=x --set auth.oidc.clientSecret=y \
  --set auth.oauth2Proxy.provider.provider=github --set auth.oauth2Proxy.provider.githubConfig.org=my-org)"
has "$gh" "\"provider\":\"github\"" "oauth2-proxy, another provider"
has "$gh" "\"org\":\"my-org\"" "oauth2-proxy, another provider"
lacks "$gh" "skipDiscovery" "oauth2-proxy, not Dex"

if helm template p "$CHART" -f "$VALUES" --set ingress.controller=haproxy >/dev/null 2>&1; then
  echo "an unknown controller rendered" >&2
  fail=1
fi

[ "$fail" = 0 ] && echo "the login is wired for nginx, Traefik and Gateway API"
exit "$fail"
}
