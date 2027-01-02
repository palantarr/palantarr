# The web app: plain files, no build step, plus the docs for its viewer
# (copied whole: a flat copy loses its folders). nginx
# passes /api to the server, so the app and its API share an origin wherever
# it runs, and fills PALANTARR_SERVER_URL and PALANTARR_VERSION into its
# config on start. Context is the repo root (for docs/).

FROM nginxinc/nginx-unprivileged:1.31-alpine@sha256:b5047b9b76845eac124358373c6852377c52e4b05834a47647e955dd91cb8f1e
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
ENV PALANTARR_SERVER_URL=http://palantarr-server:8080
# Set behind a login (the server's PALANTARR_LOGIN_SECRET); blank sends none.
ENV PALANTARR_LOGIN_SECRET=
# The address large media comes by, if not this one (the server's
# PALANTARR_MEDIA_ADDRESS): its pages may load media from there.
ENV PALANTARR_MEDIA_ADDRESS=
# Behind a login that takes the app's tokens: `true`, its provider's issuer
# and the app's client there, told at /app-login. _PER_DEVICE `true`: a
# provider that keeps one login a user at a client, where each sign-in is
# told a client of its own (<client>-000 to -fff; `1` or `2`: as many hex
# digits). _SCOPE: what to ask for beside the usual.
ENV PALANTARR_APP_LOGIN=false PALANTARR_APP_LOGIN_ISSUER= PALANTARR_APP_LOGIN_CLIENT_ID=
ENV PALANTARR_APP_LOGIN_PER_DEVICE=false PALANTARR_APP_LOGIN_SCOPE=
COPY web/nginx.conf.template /etc/nginx/templates/default.conf.template
# Lists the app files mounted at /srv/palantarr/apps, if any, on start.
COPY --chmod=755 web/apps.sh /docker-entrypoint.d/40-apps.sh
COPY --exclude=nginx.conf.template --exclude=Dockerfile --exclude=apps.sh web/ /usr/share/nginx/html/
COPY docs/ /usr/share/nginx/html/assets/docs/
EXPOSE 8080
# nginx answers /healthz itself (busybox wget is in the image).
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8080/healthz"]
