# Scope

What palantarr is not. Part of the [documentation](README.md).

- **Not media-aware in its core.** The server and the app never name a
  media type, a metadata source or an upstream app. If something can only be
  said about films, it belongs in a plugin.
- **Not a player or reader in its core.** Opening an item is a plugin's
  job: palantarr's own reader and player, or a media server's. The core
  only finds which can open it, and keeps the place someone reached.
- **Not a login system.** Signing in is a proxy's job (oauth2-proxy and an
  OIDC provider). palantarr has no passwords and no sessions.
- **Not a single binary for everything.** A plugin is a service behind the
  contract: run as its own process (a container, a pod), or hosted in the
  server as WebAssembly ([Deployment modes](administering/deployment-modes.md)).
  Either way it can be written in any language, added at any time, and fail
  on its own.
- **Not a fork of the *arr apps.** They're the reference for how each media
  type behaves; their code isn't lifted.
