# Demo games plugin

A metadata-only demo plugin showcasing **plugin-declared collapsible sidebar
groups** (`Arcade (demo)` containing **Consoles (demo)** and **Play log
(demo)**) and a **Recently played (demo)** Home widget.

- **Metadata only — never ROM binaries.** Every entry links directly to the
  upstream project's official repository or website.
- **Calendar dates are demo events** shifted relative to today and explicitly
  labelled `(demo)`.

## Attribution & licences

All games in `data/catalogue.json` are real open-source or homebrew projects:

| Title | Platform | Year | Licence | Source |
| --- | --- | --- | --- | --- |
| Super Tilt Bro. | NES | 2019 | WTFPL | https://github.com/sgadrat/super-tilt-bro |
| Nova the Squirrel | NES | 2018 | GPL-3.0 | https://github.com/NovaSquirrel/NovaTheSquirrel |
| Tobu Tobu Girl | Game Boy | 2017 | MIT (code) / CC-BY-4.0 (art & audio) | https://github.com/SimonLarsen/tobutobugirl |
| µCity | Game Boy Color | 2018 | GPL-3.0 | https://github.com/AntonioND/ucity |
| Mindustry | PC | 2019 | GPL-3.0 | https://github.com/Anuken/Mindustry |
| OpenTTD | PC | 2004 | GPL-2.0 | https://github.com/OpenTTD/OpenTTD |
| 0 A.D. | PC | 2009 | GPL-2.0 / CC-BY-SA-3.0 | https://play0ad.com/ |
| Shattered Pixel Dungeon | PC | 2014 | GPL-3.0 | https://github.com/00-Evan/shattered-pixel-dungeon |

### Covers

Only where the image itself is in the public domain or openly licensed,
each from the page that says so. The plugin serves a thumbnail of each from its own
`covers/`, with its credit beside it, compiled in: it never fetches one
(`GET /v1/images/cover/<type>/<id>.jpg`). `.github/scripts/demo-files.mjs`
makes them, and the static demo's copies. *Nova the Squirrel*'s art isn't
openly licensed (CC BY-NC-SA), so it has none.

| Title | Cover | Licence | Source |
|---|---|---|---|
| Super Tilt Bro. | The game's logo, by Roger Bidon and Broke Studio | Public domain | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Super_Tilt_Bro.png) |
| Tobu Tobu Girl | Its title screen, by Tangram Games | CC BY 4.0 | [GitHub](https://github.com/SimonLarsen/tobutobugirl/blob/048a22c2d7ebbe25811322e8692803fa86bb643a/README.md) |
| µCity | Its author's screenshot, by Antonio Niño Díaz | CC BY-SA 4.0 | [GitHub](https://github.com/AntonioND/ucity/blob/71fb08e7ca53fe4228e66316968d9c6bea3439ba/readme.rst) |
| Mindustry | Its icon, by Anuken and Mindustry's contributors | GPL-3.0 | [GitHub](https://github.com/Anuken/Mindustry/blob/40da0047a1b78bd11d384ca5ea82e5722b84e0b5/LICENSE) |
| OpenTTD | Its title screen with OpenGFX, by OpenTTD's and OpenGFX's contributors, taken by theki | GPL-2.0 | [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:OpenTTD-15.3-en.png) |
