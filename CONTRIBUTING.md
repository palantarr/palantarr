# Contributing

palantarr is experimental: names, shapes and data change without a
migration.

- **A bug or an idea**: open an issue. A security problem goes to
  [SECURITY.md](SECURITY.md) instead.
- **A plugin**: it can live in a repository of its own, in any language that
  speaks HTTP: [Writing plugins](docs/developing/plugins/overview.md).
- **A change here**: for anything big, open an issue first.

## Before you start

- [CLAUDE.md](CLAUDE.md) has the principles a change is held to. The first:
  the core never names a media type or an outside tool.
- [The dev loop](docs/developing/palantarr/dev-loop.md) runs it locally;
  [Architecture](docs/developing/palantarr/architecture.md) says where things
  are.
- Look for what's here before building it.

## A pull request

- A failing test first, then the change.
- `./palantarr.sh check` passes: it's what CI runs.
- [Conventional commits](https://www.conventionalcommits.org): `fix(server): …`.
- A change a user would notice has a line in [CHANGELOG.md](CHANGELOG.md),
  and its page in `docs/`.
- Media, pictures and test data are open, public-domain or made up, with
  their source and licence said.

Unless you say otherwise, what you contribute is licensed as palantarr is:
MIT or Apache-2.0, at the user's option.
