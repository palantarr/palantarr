# What every Rust service runs on: distroless, nonroot, and the build stamp
# (shown in the app and compared to notice a redeploy).

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
ARG PALANTARR_VERSION=local
ARG PALANTARR_COMMIT=local
ENV PALANTARR_VERSION=${PALANTARR_VERSION} PALANTARR_COMMIT=${PALANTARR_COMMIT}
EXPOSE 8080
