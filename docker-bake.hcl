# Every palantarr image, built in order with no registry: the bases first,
# then each app FROM them (named contexts).
#
#   docker buildx bake                 every image
#   docker buildx bake server web      some
#
# palantarr.sh and CI set RUST_IMAGE from rust-toolchain.toml (the one pin).
# Images are tagged <REGISTRY>palantarr-<name>:<TAG>, or TAGS (one full
# reference per line, as CI's docker/metadata-action gives them) when set.

variable "RUST_IMAGE" {
  validation {
    condition     = RUST_IMAGE != ""
    error_message = "RUST_IMAGE is unset: run ./palantarr.sh build, or set it from rust-toolchain.toml."
  }
}
variable "REGISTRY" { default = "ghcr.io/palantarr/images/" }
variable "TAG" { default = "main" }
variable "TAGS" { default = "" }

function "tags" {
  params = [name]
  result = TAGS != "" ? compact(split("\n", TAGS)) : ["${REGISTRY}palantarr-${name}:${TAG}"]
}
variable "PALANTARR_VERSION" { default = "local" }
variable "PALANTARR_COMMIT" { default = "local" }

# CI's build cache, GitHub's: CACHE_FROM=gha reads each base's and each
# binary's, CACHE_TO=gha writes them (the workspace job). Unset locally.
variable "CACHE_FROM" { default = "" }
variable "CACHE_TO" { default = "" }

function "cache_from" {
  params = [scope]
  result = CACHE_FROM == "gha" ? ["type=gha,scope=${scope}"] : []
}

function "cache_to" {
  params = [scope, mode]
  result = CACHE_TO == "gha" ? ["type=gha,mode=${mode},scope=${scope}"] : []
}

group "default" {
  targets = ["server", "server-wasm", "web", "plugins"]
}

# CI's docker/metadata-action fills this in (labels); locally it's empty.
target "docker-metadata-action" {}

target "stamp" {
  args = {
    PALANTARR_VERSION = PALANTARR_VERSION
    PALANTARR_COMMIT  = PALANTARR_COMMIT
  }
}

# ---- bases -------------------------------------------------------------------

target "rust-builder" {
  context    = "."
  dockerfile = "deploy/docker/rust-builder.Dockerfile"
  args       = { RUST_IMAGE = RUST_IMAGE }
  cache-from = cache_from("rust-builder")
  cache-to   = cache_to("rust-builder", "max")
}

# The dependencies' stage of workspace-build, built alone so CI caches it.
target "workspace-deps" {
  context    = "."
  dockerfile = "deploy/docker/workspace-build.Dockerfile"
  target     = "deps"
  contexts   = { rust-builder = "target:rust-builder" }
  cache-from = cache_from("workspace-deps")
  cache-to   = cache_to("workspace-deps", "max")
}

# Every binary. It and the two below have a cache of their own: an image's
# build makes them before it looks at its binary's.
target "workspace-build" {
  context    = "."
  dockerfile = "deploy/docker/workspace-build.Dockerfile"
  contexts   = { rust-builder = "target:rust-builder" }
  cache-from = concat(cache_from("workspace-deps"), cache_from("workspace-build"))
  cache-to   = cache_to("workspace-build", "min")
}

# The server with the WebAssembly plugin host, on workspace-build's compile.
target "workspace-build-plugin-host" {
  inherits   = ["workspace-build"]
  target     = "plugin-host"
  cache-from = concat(cache_from("workspace-deps"), cache_from("workspace-plugin-host"))
  cache-to   = cache_to("workspace-plugin-host", "min")
}

# The files a plugin's module carries that aren't in the repository: the
# folder PALANTARR_MODULE_FILES names, building one.
target "module-files" {
  context    = "."
  dockerfile = "plugins/emulatorjs-integration/Dockerfile"
  target     = "module-files"
}

# The modules of the plugins for devices, on the same dependencies.
target "workspace-build-modules" {
  inherits = ["workspace-build"]
  contexts = {
    rust-builder = "target:rust-builder"
    module-files = "target:module-files"
  }
  target   = "modules"
  args     = { DEVICE_PLUGINS = join(" ", DEVICE_PLUGINS) }
  cache-from = concat(cache_from("workspace-deps"), cache_from("workspace-modules"))
  cache-to   = cache_to("workspace-modules", "min")
}

# Each image's binary alone (deploy/docker/binary.Dockerfile), what the
# image builds from: its build pulls that, not every binary. CI caches each.
target "binary" {
  context    = "."
  dockerfile = "deploy/docker/binary.Dockerfile"
}

target "binary-server" {
  inherits   = ["binary"]
  contexts   = { workspace-build = "target:workspace-build" }
  args       = { BINARY = "palantarr-server" }
  cache-from = cache_from("binary-server")
  cache-to   = cache_to("binary-server", "min")
}

target "binary-server-wasm" {
  inherits   = ["binary"]
  contexts   = { workspace-build = "target:workspace-build-plugin-host" }
  args       = { BINARY = "palantarr-server" }
  cache-from = cache_from("binary-server-wasm")
  cache-to   = cache_to("binary-server-wasm", "min")
}

target "binary-plugin" {
  name       = "binary-plugin-${p}"
  matrix     = { p = PLUGINS }
  inherits   = ["binary"]
  contexts   = { workspace-build = "target:workspace-build" }
  args       = { BINARY = "palantarr-plugin-${p}" }
  cache-from = cache_from("binary-plugin-${p}")
  cache-to   = cache_to("binary-plugin-${p}", "min")
}

group "binaries" {
  targets = concat(["binary-server", "binary-server-wasm", "workspace-build-modules"], [for p in PLUGINS : "binary-plugin-${p}"])
}

target "runtime" {
  inherits   = ["stamp"]
  context    = "."
  dockerfile = "deploy/docker/runtime.Dockerfile"
}

# ---- apps --------------------------------------------------------------------

# An app's workspace-build is its own binary's (binary-<name>).
target "rust-app" {
  inherits = ["docker-metadata-action"]
  context  = "."
}

target "server" {
  inherits   = ["rust-app"]
  dockerfile = "crates/server/Dockerfile"
  contexts = {
    workspace-build = "target:binary-server"
    runtime         = "target:runtime"
  }
  tags = tags("server")
}

target "server-wasm" {
  inherits   = ["rust-app"]
  dockerfile = "crates/server/Dockerfile"
  contexts = {
    workspace-build = "target:binary-server-wasm"
    runtime         = "target:runtime"
  }
  tags = tags("server-wasm")
}

target "web" {
  inherits   = ["docker-metadata-action", "stamp"]
  context    = "."
  dockerfile = "web/Dockerfile"
  tags       = tags("web")
}

# A plugin that ships an image: its folder under plugins/ holds its Dockerfile.
group "plugins" {
  targets = [for p in PLUGINS : "plugin-${p}"]
}

variable "PLUGINS" {
  default = [
    "calendar",
    "library",
    "registry",
    "search",
    "activity",
    "age-restriction",
    "custom-css",
    "dashboard",
    "palantarr-games",
    "palantarr-comics",
    "palantarr-wanted",
    "inbox",
    "device-sync",
    "palantarr-movies",
    "palantarr-tv",
    "tmdb-integration",
    "palantarr-http-directory",
    "palantarr-http-download",
    "notifications",
    "llm",
    "palantarr-opds",
    "palantarr-player",
    "palantarr-reader",
    "emulatorjs-integration",
    "palantarr-videos",
    "reports",
    "palantarr-requests",
    "palantarr-fingerprinter",
    "palantarr-nfo",
    "palantarr-quality",
    "demo-books",
    "demo-manga-comics",
    "demo-games",
    "demo-films-music",
    "demo-sessions",
    "radarr-integration",
    "sonarr-integration",
    "rclone-integration",
    "readarr-integration",
    "mylar3-integration",
    "kapowarr-integration",
    "comicarr-integration",
    "emby-integration",
    "jellyfin-integration",
    "plex-integration",
    "grimmory-integration",
    "bazarr-integration",
    "qbittorrent-integration",
    "sabnzbd-integration",
    "prowlarr-integration",
    "newznab-integration",
    "seerr-integration",
    "metube-integration",
    "kubernetes-integration",
    "docker-integration",
    "homepage-integration",
    "suwayomi-integration",
    "komga-integration",
    "kavita-integration",
    "audiobookshelf-integration",
    "lidarr-integration",
    "navidrome-integration",
    "romm-integration",
    "igdb-integration",
    "paperless-integration",
    "gutenberg-integration",
    "archive-org-integration",
    "github-integration",
    "librivox-integration",
    "srrdb-integration",
    "openlibrary-integration",
    "coverartarchive-integration",
    "opensubtitles-integration",
    "youtube-integration",
    "yt-dlp-integration",
    "mangadex-integration",
    "vlc-integration",
    "dolphin-integration",
  ]
}

# The plugins a device runs itself (`on_devices` in their manifests), whose
# images carry their own module. Written by
# .github/scripts/plugin-files.mjs.
variable "DEVICE_PLUGINS" {
  default = ["calendar", "device-sync", "emulatorjs-integration", "library", "palantarr-player", "palantarr-reader", "search"]
}

target "plugin" {
  name       = "plugin-${p}"
  matrix     = { p = PLUGINS }
  inherits   = ["rust-app", "stamp"]
  dockerfile = "plugins/${p}/Dockerfile"
  contexts = merge({
    workspace-build = "target:binary-plugin-${p}"
    runtime         = "target:runtime"
  }, contains(DEVICE_PLUGINS, p) ? { modules = "target:workspace-build-modules" } : {})
  tags = tags("plugin-${p}")
}
