# palantarr

![palantarr](assets/logo.svg)

One home for all your media. Watch, read, listen and play, using the apps
you already run or palantarr's own. Every part is a plugin you can swap.

**Experimental.** It hasn't been proven on a large real library, and
anything may change between releases.

**Its own managers change your files.** The `palantarr-movies`,
`palantarr-tv`, `palantarr-games` and `palantarr-comics` plugins search
for, download, rename, replace and delete media. Try them on a copy of a
library, not your only one.

## About

palantarr does the basics (a library, requests, a calendar, users) once, for
every kind of media. Everything specific to a kind of media comes from
plugins: add the ones for the media you have, and customise the rest to suit
you.

![palantarr's home page](assets/screenshot.png)

## What it's for

| | |
|---|---|
| ![The library](docs/assets/screenshots/library.png) | **One library for everything.** Films, TV, books, audiobooks, comics and games, opened where you are. |
| ![Requests](docs/assets/screenshots/requests.png) | **Ask, and follow.** Someone asks, an admin approves, it's fetched and filed, and they're told. |
| ![A book on a phone](docs/assets/screenshots/phone-library.png) | **Family reading.** Each person's places and age limit, and books kept on an Android phone, offline. |
| ![A game](docs/assets/screenshots/game.png) | **Games on several devices.** Play in the browser or in a program on another device; saves go both ways. |
| ![The Plugin store](docs/assets/screenshots/plugins.png) | **Beside what you run.** Keep your managers and media server; palantarr asks them. |

[What each does, what isn't there yet, and what checks it](docs/operating/use-cases.md).

## Getting started

- [Run it with Docker Compose](docs/administering/docker.md): the place to start
- [Run it in Kubernetes with Helm](docs/administering/kubernetes.md#install-palantarr)
- [Compare the two ways plugins run](docs/administering/deployment-modes.md)
- [Use the desktop app](docs/administering/desktop.md) for Windows, macOS and Linux: standalone (it runs its own server, portable too) or connected to yours
- [Build the Android app](docs/administering/desktop.md#android); iOS is planned

## Plugins

Plugins add kinds of media and features to palantarr.

- [Browse plugins](registry/index.yaml): every official plugin, available and planned (in the app, the Plugin store).
- [Write your own](docs/developing/plugins/overview.md).
- [Install and manage them](docs/administering/plugins.md), from palantarr's
  registry or others you add.

## Development

To run palantarr locally and contribute, see
[Running locally](docs/developing/palantarr/dev-loop.md#local-kubernetes-minikube)
and [Contributing](CONTRIBUTING.md). A security problem: [SECURITY.md](SECURITY.md).

## Documentation

Everything else is in the [documentation](docs/README.md).

## Licence

MIT or Apache-2.0, at your option.
