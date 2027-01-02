# Changelog

Newest first.

## Unreleased

## 0.1.4 (2027-01-02)

0.1.3 was never published.

### Added
- **A Log page for administrators**: what the server did and what went wrong,
  as it happens, with plugins' own warnings and errors under their names
  ([The Log page](docs/administering/monitoring.md#the-log-page)).
- **The server can offer palantarr's apps itself**: turn on Android, Linux,
  Windows or Mac, and it fetches that app of its own version, checks it and
  offers it at `/get/`
  ([Offering the app](docs/administering/desktop.md#offering-the-app)).
- **A plugin registry may name others**, each with who must have signed its
  plugins: the store lists them beside its own, and a deployment's plugins are
  found in them ([The store](plugins/registry/docs/README.md)).
- **The Helm chart trusts palantarr's plugin repositories**: their images, each
  signed by palantarr's own workflow, pass its signature policy and can be
  installed from the app ([Kubernetes](docs/administering/kubernetes.md#opt-in-one-click-kubernetes-pod-installer)).
- **The Doctor says when a plugin the deployment runs never starts**, and where
  the reason is ([Health checks](docs/administering/plugins.md#health-checks-doctor)).
- **The app can keep a copy behind a login of the cluster's own**: name where it
  signs in (`auth.external.appLogin`), once that login takes its tokens
  ([The app's sign-in](docs/administering/users-and-login.md#the-apps-sign-in-behind-the-clusters-own-login)).

- **A check on the Doctor opens** to all it says, with buttons to what resolves
  it: the plugin's settings, permissions or details, or the store, showing what
  offers a missing capability. Its jobs' rows open too
  ([Health checks](docs/administering/plugins.md#health-checks-doctor)).

### Changed
- **The Doctor has one check for what a plugin needs of others**
  (`needs:<plugin>`, for one a capability), saying what each is used for, and
  not that the plugin can't work without it.
- **The Helm chart asks for less**: the ingress controller follows from its
  class, its pods' network rules and the login's trusted addresses from that,
  every key is made once under Argo CD too, and the media address's
  certificate is read for its fingerprint, and again as it's renewed
  ([Kubernetes](docs/administering/kubernetes.md#install-palantarr)).
- **Docker Compose takes the media address's certificate** by its file, for its
  fingerprint ([Compose](docs/administering/docker.md#large-media-by-an-address-of-its-own)).
- **`.env.example` has every setting**, commented out where it isn't needed
  ([Compose](docs/administering/docker.md#settings)).

### Fixed
- **A scan doesn't fail because nothing may compare its files**: with no
  quality plugin, or one not approved, it says so once, and lists the rest.
- **A list's words aren't cut off on a phone** where the row doesn't open to
  tell them: in Settings, a plugin's details and the rest.
- **The app signs in to a server whose login is its own page alone**: it says
  so and goes on there, in place of an error and a Try again that couldn't help
  ([The app](docs/administering/desktop.md#desktop-app)).
- **A followed YouTube channel's videos stay while YouTube's feed fails**: the
  last ones read stand for a day, in the library, calendar and search.

## 0.1.2 (2027-01-02)

0.1.1 was never published.

### Added
- **The app can trust a server's own certificate**: give it your authority's,
  trust exactly the one the server shows, or check nothing, each with what it
  means, for that server alone
  ([The app](docs/administering/desktop.md#a-server-with-its-own-certificate)).

### Fixed
- **The Android app trusts the authorities you installed on the device**, so it
  connects to a server whose certificate is signed by your own
  ([The app](docs/administering/desktop.md#a-server-with-its-own-certificate)).
- **A server at home whose certificate is refused is said to be so**, where
  setup went on without encryption; a connection that isn't encrypted is
  warned of plainly.
- **The phone app carries its release's plugin store**, as the other apps do.
- **On Linux, a media address with a certificate of its own plays in the app's
  window** too, as on the other systems, where you told the app to trust it
  ([The app](docs/administering/desktop.md#a-server-with-its-own-certificate)).
- **On a phone, a server whose certificate isn't checked is marked on its
  sign-in page** as well, in a bar above whatever page is shown.

## 0.1.0 (2027-01-01)

The first release.

### Added
- **Large media by an address of its own**: where a tunnel or proxy won't
  carry video, films, downloads and streams come by another name, for which
  files and media types an admin sets. Its certificate may be your own; the
  apps are told which to trust
  ([Kubernetes](docs/administering/kubernetes.md#large-media-by-an-address-of-its-own),
  [Compose](docs/administering/docker.md#large-media-by-an-address-of-its-own)).
- **A sign-in provider with a certificate of your own authority's**: name a
  ConfigMap holding it in the chart's `auth.oidc.caConfigMap`
  ([Users and login](docs/administering/users-and-login.md)).
- **A plugin's key from a Secret the cluster holds**: the chart's
  `plugins.env` takes `valueFrom`
  ([Kubernetes](docs/administering/kubernetes.md#plugin-configuration)).
- **A title's extras are its own**: trailers, featurettes, samples and the
  like in a film's, series' or video's folder are listed and played from its
  page, and no longer kept as titles or waiting in the Inbox
  ([Movies](plugins/palantarr-movies/docs/README.md#extras)).
- **A cover for what nobody made one for**: a disc, a home video or a film no
  catalogue knows gets the picture its disc carries, or a frame of itself,
  kept beside the file, once the VLC integration is on. A cover made for the
  title goes first, and takes a frame's place once there is one
  ([Beside the media](docs/administering/storage.md#beside-the-media)).
- **Emby**: its films and series in the library, search, Calendar and Home,
  played here (converted where the browser can't) or opened there, how far you
  got, and new titles picked up as they arrive. Nothing needs Emby Premiere but
  converting on graphics hardware
  ([Emby integration](plugins/emby-integration/docs/README.md)).
- **GameCube and Wii games play in the browser**: Dolphin runs them on the
  server and streams them, by keyboard or gamepad, with each user's saves and
  four saved moments a game kept as theirs. Dolphin is fetched once an admin
  approves it ([Dolphin integration](plugins/dolphin-integration/docs/README.md)).
- **A download is in Activity once**, however many plugins list it: titled as
  its manager has it, with its client's progress and Remove. Two that nothing
  says are the same each keep their row.
- **Settings with fixed values are picked, not typed**: an indexer's protocol,
  a notification channel's type, MangaDex's content ratings and the like. A
  value set any other way is refused, or marked not valid, with the choices
  in the plugin's guide.
- **The demo shows a disc playing**: a recording of one with its menus, and
  what it takes to play yours.
- **A file that can't be whole is marked**: a library scan finds a disc image
  never finished, a video cut short, a comic, book or game's archive without
  its index, says so on its title, in the scan's line and in the Doctor, and
  the library filters by it. Nothing is deleted or fetched again for it
  ([Storage](docs/administering/storage.md#a-file-that-cant-be-whole)).
- **The store shows what a plugin does**: most integrations' listings had a
  picture of their settings alone, and now have their library, search, view or
  Home widget.
- **Another copy of a title, from its page**: **Copies** lists the others held
  and makes the one you pick the title's own. No file moves, and scans keep
  your choice.
- **A released app's store lists that release's plugins**, not the ones being
  worked on, and still lists them with the registry out of reach.
- **A disc goes on where you left it**, and its **Options** has the film's
  sound, subtitles and chapters, and the disc's menu
  ([Playing discs](plugins/vlc-integration/docs/operating.md)). A Blu-ray's
  image plays from a library its plugin doesn't mount, once an admin approves
  it.
- **Copies of your data in your own storage**: saves, places, requests and the
  rest go by themselves to WebDAV, SFTP, S3, SMB, Dropbox, Google Drive or
  another cloud drive you link, as ordinary files, or encrypted if you choose.
  Any of them can be brought back, on this server or another
  ([Your data](docs/operating/my-data.md#copies-in-your-own-storage),
  [rclone](plugins/rclone-integration/docs/README.md)). An admin turns the
  plugin on and approves rclone.
- **Covers from where files are fetched**: a file from an open web directory
  shows the picture beside it, or the one its source names; a game imported
  from one, or from a GitHub project, gets its project's art in its system's
  `images` folder ([Beside the
  media](docs/administering/storage.md#beside-the-media)).
- **Covers for videos**: the picture beside a video's file, the one beside its
  download, or its YouTube thumbnail, kept beside it
  ([Videos](plugins/palantarr-videos/docs/README.md#covers)).
- **Titles kept converted**: a device that can't play every file can keep what
  Jellyfin or Plex converts as it plays, and play it with the server out of
  reach (**Settings → This device**, off to begin with;
  [Desktop app](docs/administering/desktop.md#desktop-app)).
- **A plugin that replaces another gets what it kept**: everyone's too, once an
  admin says so in the new one's details
  ([Plugins](docs/administering/plugins.md#replacing-a-plugin-with-another)).
- **Media kept on another machine**: a plugin mounts more than one media volume
  (`mediaStorage.more`), so a library on a share sits beside downloads on this
  machine ([Storage](docs/administering/storage.md#a-library-on-another-machine)).
- **A game of several files is one game**: a disc's sheet with its data, all its
  discs, its updates and add-ons, and other copies of it, moved, replaced and
  removed together ([Games](plugins/palantarr-games/docs/README.md#a-games-files)).
  The copy opened is the one its quality profile likes best. In the browser,
  several discs load together and are changed in EmulatorJS's **Disk** menu.
  An update or add-on waiting in the downloads folder goes beside the game that's
  here.
- **Another copy of a title is chosen from its page**: **Copies** lists those it
  has and opens the one you pick; scans leave your choice
  ([Games](plugins/palantarr-games/docs/operating.md#opening-another-copy)).
- **Leave out files you don't want offline**: **Settings → This device** says
  which kinds of a title's files stay on the server, its other copies to begin
  with. Device folders follows it
  ([Desktop app](docs/administering/desktop.md#desktop-app)).
- **A job says what it counted**: its message has counts and a few examples, and
  the Jobs page opens the whole list.
- **Large game and comic libraries scan in parts**: a scan lists what it read
  in ten minutes and the next ones read on. **Read whole files**, off, lists
  everything by names and headers, for a library over a network.
- **An older version of a plugin never runs over what a newer one wrote**: it's
  refused, and the Doctor says so. A newer one is asked to bring older data
  forward, and the Doctor says if it couldn't.
- **A plugin newer than your palantarr says so**: one that needs what your
  server doesn't have isn't run half-understood. The store says to update
  palantarr first, and the Doctor names what's missing.
- **The demo opens real media**: a book, an audiobook's chapter, a comic, a
  manga, a film, a recording and a game, all open or public domain, in the
  viewers palantarr has. What you change in it (a request, a follow, your
  place, a setting) lasts until you close the tab, and is yours alone.
- **A title kept offline opens offline**: a device keeps with it what the
  plugin that opens it needs, from your server, and says so where it can't.
- **EmulatorJS's cores are all fetched once you approve them**, the Game Boy's
  and the other three that came in its image included.
- **PSP and DOS games in the browser**: a viewer may have threads, once an
  admin approves them, over https in Chromium on a computer. DOS's core
  doesn't run the programs tried yet.
- **Saves in a folder already in use**: **Save's file name** can have `{folder}`,
  your library's folder a game is in, so a save goes where another
  program keeps it. A folder that can't be reached for a while is said.
- **Many more game platforms**: a library's folder for any that palantarr can
  open, and other widely kept ones, is listed ([Palantarr
  Games](plugins/palantarr-games/docs/README.md)), and so is another
  platform's file in a platform's folder.
- **How well something opens**: a plugin can say it of each kind (works well,
  partly and why, not tried), and until you choose, the best is tried first.
  Your choice is now kept for that kind of item, such as one platform's games.
- **Console firmware of your own**: games that need it (ColecoVision, 3DO,
  Mega CD, PC-FX) open in the browser once an admin names the folder you keep
  it in. A viewer's check can say no to one kind of item.
- **Blu-rays and DVDs with their menus**: a decrypted disc in your library, an
  image or its folder, plays in palantarr as it would in a player: its menu,
  its popup menu over the film, chapters, by keyboard, gamepad or mouse
  ([VLC integration](plugins/vlc-integration/docs/README.md)). An encrypted
  one is refused. A disc's own programs run closed off from the network and
  every other file.
- **Sessions**: a third way a viewer opens. A plugin runs a program and its
  picture and sound show in the app's own player, your keys, pointer and
  gamepads sent back. The stream's format is
  [written down](docs/developing/plugins/sessions.md), so a plugin in any
  language can serve it; **Demo sessions** shows it.
- **A session opens where you left it**, if its plugin says where that was. Its
  **Options** menu has what the plugin lets you choose. One that takes text
  takes yours, typed or pasted, and gives text back when you press **Copy
  text**; it never reads your clipboard.
- **A plugin can read a title's files through palantarr**, once an admin
  approves it, for a user who may play them: for files on a machine the
  plugin can't reach.
- **A plugin's chart can give it** shared memory, writable folders, volumes
  for programs and saves, a runtime class and groups (`runs`), all off by
  default.
- **Fingerprinter**: says what kind of file each one is by what's in it, so a
  game goes to its platform whatever its name or folder, one outside every
  platform's folder too. **File types** on a title corrects it, for good.
- **Ask for part of a title**: a season or an episode, from a series' own
  **Choose parts**, also when some of it is in the library. Any plugin offers
  it by answering `request.parts`; TV does.
- **Download my data**, in Your settings: all that's kept for you, as one
  file that opens without palantarr, your saves as files an emulator reads.
  **Bring it back** puts one onto this server or another, and keeps what's
  of a title that isn't there until it is
  ([Your data](docs/operating/my-data.md)). A plugin adds what only it knows.
- **Requests keep up while you watch**: a status changes on the open page.
- **A new title is picked up once your media server is back**: one that
  arrived while it was down is told again each minute, for a week.
- **GitHub integration**: an indexer of the files in the releases of the
  GitHub projects you choose.
- **A link to the library names no plugin** (`View::link_reading`), so it
  opens whichever plugin browses the library.
- **Games knows `.3dsx`, `.nro` and `.dol`**, and no longer takes another
  platform's file for a game.
- **The dev stack's media** has a game for each of eleven more platforms.
- **Every library is split in the sidebar**, by a field its plugins name
  (films by genre, games by platform, books by author): its ten most common
  values, each opening the library filtered to it, then a link to them all.
  The arrow beside a library hides them, as Your settings do.
- **A download its source fails for the moment is tried again** by HTTP
  download, a few times over a few minutes, before it counts as failed.
- **In-game saves as files**: name a folder, and each game's save in the
  browser is a file there too, for another program, and back again.
- **Device folders laid out as your program wants them**: by any field a title
  has (`{platform}/{file}`), and a folder of its own name for one value of it.
- **Games finds a folder by its usual names** (`psx` or `ps1`), knows 14 more
  platforms, NES among them, and a scan says which folders it skipped.
- **A game saved in two browsers keeps both saves**, for you to choose.
- **Playing goes on in the background**: the lock screen, a headset's keys and
  the media keys show and control it, in the Android app too, with the screen
  off.
- **Pop out**: a film in a window of its own, over everything else, in a
  browser that can and in the Android app.
- **Play picks the copy**: a title several plugins hold lists each one beside
  Play, and your place in it is the same in all of them.
- **Files your browser can't play** are converted as they play, by a Plex or
  Jellyfin server that has them.
- **Playing on after a long pause**, where you were, not from the start.
- **Saving to an Android phone goes on with it locked**: a notification says
  so until it's done.
- **Master System and Game Gear games play in the browser**, their saves and
  states kept. ([EmulatorJS](plugins/emulatorjs-integration/docs/README.md))
- **A kept game plays with your server away**: the emulator runs on the
  device, and saves made there are sent once the server is back.
- **Missing**: a title whose file was deleted from the library says so, and
  isn't fetched again until you ask for it.
- **A download that may be either of two titles of one name** waits in the
  Inbox for you to pick, as does a comic of another year than the one kept.
- **A game's region isn't part of its name**: "Kestrel (USA)" is the
  "Kestrel" you request.
- **`on_devices`** in a plugin's manifest is one choice in place of three
  switches: `always`, `on_request`, or `on_request_for_shared_folders` for one
  that works on files other programs keep on a device.
- **Device folders installs from the app** when your server runs it: Install,
  Update and Remove on the Plugins page and in Settings, This device. It's
  offered, never installed by itself.
- **A save reaches your server within about half a minute**, and Device
  folders says when the device can sleep. A folder's media type is picked by
  name.
- **Begin again**, when another version made the app's data: it's moved aside,
  never deleted, and the app starts anew.
- **Shelves**: rows of what you're partway through, what you've finished and
  what's new above each library, your own from any filters, and a Continue
  widget on Home.
- **Game saves and other files of yours on every device**: Device folders can
  keep a folder of your own files the same on each. A file changed on two is
  kept in both versions until you choose.
- **A server put back from a backup**, or begun again, gets back what it lost
  from the devices that follow it, and never overwrites their newer files.
- **Get the app**: a page on your server, open without signing in, offers
  your own app files for Android, Linux and the Steam Deck, Windows and Mac,
  each with its steps and checksum. Invites link to it.
- **Device folders**: titles kept offline are copied into folders you
  choose on the device, for its other programs, and never over a file
  changed there. Installed on the device by its user.
- **The app for Linux and the Steam Deck**: `./palantarr.sh linux` builds an
  AppImage, its web view and codecs included, and checks it starts on
  another distribution. A `.portable` file beside it keeps its data there.
- **Choose how a library is shown**: a slider sizes the covers, a list joins
  the covers and the table, and **View** says whether covers have titles and
  which details the list and the table show. Kept per media type.
- **A framed plugin screen can keep values** (`storage(name)`, as in the
  app), so a device's library keeps its view and filters.
- **Where someone got to is kept by the server**, each user's own: until now
  it was only passed to plugins, and none kept it. Reached offline, it's
  kept on the device, answered while the server is away and sent on when
  it's back; of two, the one reached later stands.
- **A copy gets its plugins from its server**: a device keeping a copy has
  the library, calendar, search, reader and player from the server it
  follows, with no registry, and they work with that server away. They run
  sandboxed, and following a server approves nothing.
- **Library on a phone**: filters, sorting and view sit behind a Filters
  button that counts the filters set.
- **Setup, profiles and invites**: the app asks on first start whether to
  connect to a server, by its address or a scanned code, or to use the
  device on its own. A custom frontend can show only some media types, held
  to by the server and on a copy offline, and say what a device starts by
  keeping. An admin invites someone to one with a link or QR code that
  holds no secret, and can say which group they start in. The reader and
  games plugins bring one each.
- **A copy has its server's screens**: a device keeping a copy shows that
  server's plugins too, their pages, widgets, viewers and actions, asked of
  the server as you, so a title can be requested from it. Offline they stay
  in the menu and say they need the server.
- **Kept titles look after themselves**: a kept title whose file changed on
  the server says it's out of date and is kept again, the old copy playing
  until the new one is whole. Rules in Settings → This device keep what you
  asked for as it arrives, and what you tagged, under a limit; what you
  keep yourself is never removed. An archive is kept once.
- **A copy of a server behind a login**: the desktop and Android app signs
  in to it with a code approved in any browser, as its own client
  (`palantarr-app`), revoked apart from the command line's. The login is
  sealed in the app's data folder and renewed as it lapses; when the
  provider refuses, the app asks to sign in again, and what's kept or
  waiting stays. Needs `auth.bearerTokens` (Compose:
  `PALANTARR_AUTH_BEARER_TOKENS`).
- **Groups of your own**: an admin makes, renames and removes groups on the
  Users page and picks what each may do. Keeping a title offline is a
  permission of its own (`keep_offline`), apart from `download_media`.
- **Offline, the calendar and art for titles not held yet**: a copy of a
  followed server keeps its calendar as last seen beside its library, and
  a thumbnail of the art of each wanted or upcoming title as it's shown
  (`art-cache/`, bounded by `PALANTARR_ART_CACHE_MB`, least lately shown
  dropped first), which answers offline and is dropped once the title is
  held.
- **A hosted yt-dlp download's progress moves as it runs**: the queue job
  follows each launch as yt-dlp writes, recording its progress as it
  changes, rather than once a run.
- **The Android app launches apps**: a plugin's program there is an app it
  names, approved as installed (its package and signing certificate
  pinned) and started by intent, its values checked as a program's
  arguments are, each launch logged. With a copy of a server kept, a
  plugin installed on this device launches here, on desktop too.
- **The Android app keeps serving with the screen off**: while it's the
  server, a notification says so, with a Stop that closes the app. HTTPS
  from it works (Android's own certificate checks), and it reaches servers
  on the home network over `http`.
- **The Android app can be the server**: it embeds the server and Wasm
  plugin host as the desktop app does, and asks on first start what this
  device is: the server, a client, or a client keeping a copy, changed in
  Settings. Its data is in the app's own folder.
  `./palantarr.sh android-run` runs the APK on an emulator and checks it.
- **Your settings follow you to a desktop app keeping a copy**: theme,
  start page, each device's order of ways to open and the rest go both
  ways with your documents, the setting changed last winning
  (`POST /api/v1/sync/settings`).
- **Keep offline, and an offline library**: a desktop app keeping a copy
  of its server shows the server's library as last seen (its media types,
  the sidebar's counts and search too), *available*
  meaning playable from this device (**Available offline**; the rest
  greyed). **Keep offline** on an item fetches its files through the
  server's downloads into the app's data folder, its art beside them;
  the app's server serves them with the server out of reach, and
  Settings lists them with sizes and Remove (`/api/v1/kept`). A file gone
  is caught on start. An unkept item's art is passed through, never kept.
- **The desktop app keeps a copy of its server**: connecting, it may keep
  a copy on this device: its embedded server follows the server, the
  window talks to it and works offline, and the user's documents sync
  both ways, at once before a viewer opens and after it closes too.
  Settings shows when it was last in step, what waits, and why it
  stopped short, with Retry (`GET /api/v1/sync/status`,
  `POST /api/v1/sync/now`). A server behind a login can't be kept yet.
- **The desktop app asks what this device is**: on first start, the
  server (its embedded one) or a client of a server at an address, which
  then starts no embedded server; kept in its data folder, changed in
  Settings. A portable copy starts offline with the plugins it installed
  online. `PALANTARR_DESKTOP_REMOTE_ONLY` is gone: choose a client.
- **The desktop app runs plugins' programs**: its embedded server has a
  launcher, so a hosted plugin (yt-dlp integration) runs its approved
  programs there; those it fetches are kept in the data folder's
  `programs` (beside the executable when portable).
- **A followed tag's requests go straight through**: a request a follow
  opens is sent to its plugin at once, the follow being its follower's
  approval, held to their group's rules, policies and quotas; a title
  refused them is marked **Refused** on the Following tab. A plugin may
  now ask for an item in a user's name on its own account (`for_user`,
  with `request` approved), for a user it keeps something for.
- **Programs fetched from their archives**: a program's download may name
  a `member`, its path inside a `.zip`, `.tar.xz` or `.tar.gz`; approving
  it with no path fetches the archive (its size and SHA-256 held) and
  keeps that one file. yt-dlp integration names ffmpeg 8.1's and deno
  2.9.8's published archives, so all three can be fetched on a desktop.
- **A demo of public-domain works across media types**: Frankenstein,
  Dracula and Sherlock Holmes as books, LibriVox readings and silent
  films, a 1948 comic and a 1915 recording, so `author:"Mary Shelley"`
  finds four types; covers fetched by `demo-files.mjs` from approved
  public-domain sources, thumbnailed and credited.
- **Following a tag**: follow `director:`, `studio:`, `collection:` or
  any tag from its link, to be told of each new title, have it added to
  your requests, or only see it; the titles to come show in Discover and
  the calendar. Catalogues answer `catalogue.tagged` (TMDB, IGDB).
  ([Requests](plugins/palantarr-requests/docs/README.md#following-a-tag))
- **Plugins fill their tags, by meaning across types**: `author` (who
  wrote it: a book, a comic, a screenplay), `artist`, `studio` (a film's
  company, a game's developer), `publisher`, `genre`, `collection`,
  `director`, `cast`, `narrator`, from TMDB, IGDB, MangaDex and the media
  servers and managers; the native managers keep them with the title.
  ([Items and fields](docs/developing/plugins/contract.md#items-and-fields))
- **Tags across media types**: a `tags` field is a tag, its id the
  prefix, now singular (`genres`, `authors`, `subtitles` and plugins'
  `tags` and `languages` are `genre`, `author`, `subtitle`, `tag` and
  `language`). The library page takes `<prefix>:<value>` terms in `q`
  (`genre:horror author:"Ana Bell"`) across every type declaring the
  prefix, and each user keeps tags of their own on items
  (`/api/v1/tags`), the `tag` field. In the app, an item's tags are links
  to the library filtered by them over every type; the library's search
  box takes the terms as chips, offering prefixes and values as you type,
  and names the terms matching nothing; an item takes your own tags.
  ([Items and fields](docs/developing/plugins/contract.md#items-and-fields),
  [Library](plugins/library/docs/operating.md))
- **Your picture from your login**: with a login that gives one (Google,
  Entra, Keycloak; not the bundled Dex), the app shows the picture in
  place of your initial, unless you chose your own. The chart's
  oauth2-proxy is 7.15, configured by its alpha config: provider flags
  move from `extraArgs` to `auth.oauth2Proxy.provider`. ([Users and login](docs/administering/users-and-login.md))
- **Why a source failed, said**: a merged view says a source "took too
  long", "is limiting requests; trying again after <time>" or "refused
  palantarr's credentials" (with **Settings** for an admin) apart from one
  that didn't answer, and a library's first scan doesn't ask a limiting
  catalogue again before the time it gave, nor take a refused key for an
  outage. A failure's `kind` gains `timed_out`, `refused` and `limited`
  (`retry_after`). ([Contract](docs/developing/plugins/contract.md))
- **Gateway API**: the chart routes through a Gateway as well as nginx or
  Traefik (`ingress.controller: gateway`, `ingress.gateway.parentRefs`),
  login asked of oauth2-proxy by Gateway API's external auth or the
  cluster's own filters. ([Kubernetes](docs/administering/kubernetes.md))
- **Films and series found by their other names**: with nothing taken from
  a search by its title, a film or series is searched for by its first
  three other names (original title, titles abroad), and a release by any
  of its names is it. ([Palantarr Movies](plugins/palantarr-movies/docs/README.md))
- **Cover Art Archive**: `coverartarchive-integration` answers `artwork`
  for music: a cover for each item with a MusicBrainz release (or release
  group), served through palantarr and asked of the archive only when
  shown. No key. ([Cover Art Archive](plugins/coverartarchive-integration/docs/README.md))
- **Emulator saves from two devices are both kept**: a save, state or
  settings changed on two devices before they were in step shows under
  Saves as its own entry, from another device with when, to load, keep or
  delete. ([EmulatorJS](plugins/emulatorjs-integration/docs/README.md))
- **Your documents follow you between servers**: a server following
  another (`PALANTARR_FOLLOWS`) keeps its user's plugin documents in step
  both ways, offline writes sent when it's back, conflicts settled by each
  collection's declared rule. ([Following a server](docs/administering/configuration.md#following-a-server))
- **yt-dlp hosted**: yt-dlp-integration builds as a WebAssembly
  component too; hosted, it runs yt-dlp through the desktop app's
  launcher with the same arguments, following each download to its end,
  and says what to approve where. Its image now has deno, so YouTube
  downloads natively. ([yt-dlp](plugins/yt-dlp-integration/docs/README.md))
- **A program fetched for you**: approving a plugin's program with no
  path fetches the download it names for this machine, its size and
  SHA-256 checked, and keeps it. ([Programs](docs/administering/plugins.md#programs))
- **Ways to open, in your order**: an item opens with the first of its
  viewers in your order for its media type on this device; one that says
  it can't (its plugin's own check) is skipped, with why. ([Using palantarr](docs/operating/using.md#clicking-an-item))
- **Plugins run programs on your own machine**: a plugin declares the
  programs it runs and how; a server on your own machine launches them once
  an admin approves each with its path. ([Programs](docs/administering/plugins.md#programs))
- **yt-dlp's programs declared**: yt-dlp, ffmpeg and deno, as the
  templates it runs. ([yt-dlp](plugins/yt-dlp-integration/docs/README.md))
- **A film's subtitles**: its tracks' languages, and its sidecar `.srt`s
  as assets the player offers, brought with it on import. ([Movies](plugins/palantarr-movies/docs/README.md#subtitles))
- **A game's own saves and settings kept**: the emulator keeps each
  user's in-game saves, save states (a slot each) and settings on the
  server, listed and deletable under Saves; closing a viewer waits for
  what it's saving. ([EmulatorJS](plugins/emulatorjs-integration/docs/README.md))
- **A download already on disk**: HTTP download completes a download
  whose file is already there, by the source's size and digest, without
  fetching it again. ([HTTP download](plugins/palantarr-http-download/docs/README.md))
- **Monitor a title**: Monitor or Unmonitor beside a title's Releases
  has the scheduled search look for it, so a scanned film below its
  cutoff is upgraded (Movies, TV, Games, Comics).
- **MPEG program streams probed**: `.mpg` and `.vob` files' video
  (MPEG-1/2, picture size), audio (MPEG, AC-3, DTS, LPCM), subtitles and
  duration; they were read as audio only.
- **Search again**: a title whose search found nothing because an
  indexer failed or was held is searched again when that indexer's
  back-off ends, a few times, before the hourly search takes over
  (Movies, TV, Games, Comics).
- **One library item by key**: `library/page?key=<plugin>:<type>:<id>`
  answers that item alone, so a library deep link no longer pages
  through the whole library; the unpaged `/library` is gone.
- **Leaving a game**: a viewer that takes the keys and pad (the
  emulator) keeps them all; hold `Esc`, or press Select and Start
  together, to close it. ([EmulatorJS](plugins/emulatorjs-integration/docs/README.md))
- **What an import disagrees with**: each disagreement (running time,
  another title or year, ids, languages) is listed on the import's
  history entry, not only in its text; an indexer's ids decide which
  title a release is, before the ids in its name.
  ([Movies](plugins/palantarr-movies/docs/README.md#identifying-files))
- **Open Library**: `openlibrary-integration` answers `artwork` for books
  and audiobooks: a cover for each item with a valid ISBN, served through
  palantarr and asked of Open Library only when shown. No key.
  ([Open Library](plugins/openlibrary-integration/docs/README.md))
- **Keyboard, remote and gamepad**: the arrows move to the nearest
  control in that direction, into a plugin's frame and out past its edge;
  `Esc`, `Backspace` and a remote's Back go back; a gamepad's d-pad, A
  and B are the arrows, `Enter` and `Esc`. Every control is a button or
  link with a focus ring, and nothing shows on hover alone.
  ([Using palantarr](docs/operating/using.md#getting-around))
- **A TV frontend**: Library offers a premade `tv` frontend, the Library
  and search in large type with no sidebar; any frontend can have
  `large`. ([The TV frontend](plugins/library/docs/README.md#the-tv-frontend))
- **The miniplayer**: a viewer opens full screen; **Miniplayer** floats
  it over the app, moved by its title and resized from its corner (by
  pointer or the arrow keys), reopening where it was left per user and
  media type; **Dock** keeps it in the bottom bar across pages, and what
  it plays carries on. The browser's Back closes a full-screen viewer.
  ([Using palantarr](docs/operating/using.md#clicking-an-item))
- **Viewers**: a plugin may contribute `viewers` (a verb, Play, Read or
  Launch, and the content types it accepts), matched against an item's
  `asset_types`; the inspector offers each as a button. A viewer streams
  from a short-lived asset grant URL (`/api/v1/asset-grants/{token}`, no
  session cookie, its answers sandboxed) and saves its place through
  `progress.write`, resumed next time. ([Viewer](docs/developing/plugins/reference.md#viewer))
- **Player**: `palantarr-player` plays video and audio: sidecar `.srt`
  and `.vtt` subtitles, skip back 15 s and on 30 s, speed, a track picker
  and the next track on its own, audio on a stage with its artwork, a
  series' episode and air date below. Each step and byte count shows as
  it loads, and a failure offers Retry. ([Player](plugins/palantarr-player/docs/README.md))
- **Reader**: `palantarr-reader` reads CBZ and CBR, EPUB, PDF and image
  sets, CBZ and EPUB by Range a page or chapter at a time, the next ones
  fetched ahead. One or two pages (two on a wide screen), left to right
  or right to left (manga's default); EPUB paginated or scrolled, with
  its images or as plain text. ([Reader](plugins/palantarr-reader/docs/README.md))
- **EmulatorJS**: `emulatorjs-integration` launches GB, GBC, GBA and NES
  ROMs in a framed, self-hosted EmulatorJS (only cores whose licences
  allow it, each file pinned, no outside calls), with on-screen controls
  a mouse can press, and each user's save states in their own store.
  ([EmulatorJS](plugins/emulatorjs-integration/docs/README.md))
- **Viewers for what's already there**: Jellyfin, Plex, Audiobookshelf,
  Kavita, Komga, Navidrome and RomM open an item in their own app;
  YouTube's videos open on YouTube. The native managers list a title's
  files, and the primary ones inside a ZIP, as assets streamed by Range;
  Project Gutenberg, LibriVox and HTTP directory stream theirs.
- **Videos**: `palantarr-videos`, a manager for a folder of videos
  (clips, web videos, home movies): it scans and streams them, takes
  wanted videos by URL or from a video catalogue or indexer, hands them
  to a downloader and imports them, never over a file already there.
  It works with none of those too. ([Videos](plugins/palantarr-videos/docs/README.md))
- **YouTube and yt-dlp search**: with a Data API key, YouTube's search
  covers all of YouTube (the key sent as a header). A URL typed into
  search is read by yt-dlp when its host is allowed and public; every
  yt-dlp connection goes through a proxy in the plugin that resolves it
  itself, so a name that resolves elsewhere reaches nothing.
  ([yt-dlp](plugins/yt-dlp-integration/docs/README.md))
- **The public media API**: `/api/media/v1`, a versioned, additive API
  for scripts and apps over what palantarr merges (library, search,
  calendar, downloads, progress, events), held to the same permissions
  and policies as the app; its OpenAPI 3.1 document is generated from
  the types and served at `/api/media/v1/openapi.json`. Behind the
  chart's login, `auth.bearerTokens` lets them sign in with an OIDC
  token. ([Public media API](docs/developing/palantarr/media-api.md))
- **Notification channels**: a generic JSON webhook (a bearer token or
  a header of its own), Discord, Slack, ntfy, Gotify, Telegram and
  Apprise, each tested before saving. A user's personal webhook and
  digests carry only what they'd hear live; a personal webhook on this
  machine or a private network is refused at save.
  ([Notifications](plugins/notifications/docs/README.md))
- **The inspector, for items and calendar entries alike**: artwork and
  title, then what you can do (Play, Read, Launch, request, open
  elsewhere), then the fields by kind, the rest under **Details**; a
  part's image beside it. A card with no art shows its file type.
- **The calendar by media type**: a month's day shows three entries and
  "+N more", one plugin's many on a day gathered as one; entries are a
  dot and a title; pills filter by media type. A media type's page
  switches between **Library** and **Coming up** in its toolbar.
  ([Calendar](plugins/calendar/docs/README.md))
- **An Activity group in the sidebar**: views may be in the `activity`
  section; Dashboard, Reports, Activity and History are, folded per user.
  The footer is two rows, and each library media type shows its count
  (held of all, `0/1`, where some are only wanted).
- **Discover across media types**: the lists are kept per user for a
  while, alike across types, filtered by media type.
  ([Activity](plugins/activity/docs/README.md))
- **A request-first page**: Requests' **Request media** searches one
  media type, each result saying whether it's in the library or asked
  for already, and from which plugin, else **Request**. The Requests
  frontend opens on it; the Requests view's **New request** opens it.
  ([Palantarr Requests](plugins/palantarr-requests/docs/README.md#the-requests-frontend))
- **Art beside the media**: the native managers read a title's art from
  beside its files and stream it from there: Movies' poster, TV's
  series and season posters and episode thumbs, a comic's own cover
  (`ComicInfo.xml`'s front cover, else its first page, from a CBZ, CBR or
  CB7), Games' EmulationStation `gamelist.xml`. On import, what's missing
  is fetched from the `artwork` providers and written beside the title,
  never over a file there. An item's own art goes before a provider's.
  ([Beside the media](docs/administering/storage.md#beside-the-media))
- **Games**: EmulationStation's `gamelist.xml` is read (a ROM's name,
  year and art) and a game imported is added to it; a game is searched
  by its other names too; the Game Boy and Game Boy Color are default
  platforms. ([Palantarr Games](plugins/palantarr-games/docs/README.md))
- **A download leaves its client once imported and done seeding**: a
  download says whether it seeds (`seeding`; qBittorrent's until it stops
  at its share limits); the manager removes it then, keeping the
  library's copy. ([After an import](docs/administering/storage.md#after-an-import))
- **The Internet Archive for comics, games and series**: it answers
  indexer searches for them besides its own types, streams its covers,
  and offers artwork for `iarchive` ids, which LibriVox's recordings
  carry. ([Internet Archive](plugins/archive-org-integration/docs/README.md))
- **HTTP directory sources narrowed**: a source's `library` off keeps it
  out of the Library, its files only answering indexer searches; its
  `include` keeps only the files it names; a search matches a file's URL
  and its source's name too.
  ([Palantarr HTTP directory](plugins/palantarr-http-directory/docs/README.md#settings))
- **A plugin that fails to answer isn't waited on again**: the library,
  calendar, search, widgets and artwork ask each plugin through a
  breaker; one that timed out, couldn't be reached or answered 5xx fails
  at once, saying since when, and is asked again on a doubling wait.
  ([The plugin contract](docs/developing/plugins/contract.md#endpoints))
- **The Doctor streams**: `GET /api/v1/doctor` answers a line per check
  as it finishes (NDJSON); the page draws each row as it arrives.
  ([Troubleshooting](docs/administering/troubleshooting.md))
- **A plugin reaches a named user's data from jobs and events**:
  `/api/v1/store/users/{user}/{collection}` on the plugin port, and the
  users it keeps something for.
  ([Storage](docs/developing/plugins/settings-and-storage.md#storage))
- **Setting groups**: a setting's `required_group` makes the plugin set
  up once any one of the group has a value; the Assistant's connections
  and device model are one.
  ([Settings](docs/developing/plugins/settings-and-storage.md#settings))
- **Dialogs and downloads in framed screens**: the host's `confirm`,
  `prompt` and `download`, drawn as the app's dialog; a frame follows
  the theme as it changes.
  ([A plugin's screens](docs/developing/plugins/ui-and-contributions.md#a-plugins-screens))
- **Custom CSS on load**: the saved CSS applies as the app starts.
  ([Custom CSS](plugins/custom-css/docs/README.md))
- **Previews in the store**: a registry listing's `screenshots` of its
  views and Home widgets show on its card before install.
  ([Registry](plugins/registry/docs/README.md#registries))
- **A dev stack of real media**: `./palantarr.sh up` runs every plugin
  but the demos, on a shared media volume, and requests
  `deploy/dev/media.json`'s public-domain titles of every media type;
  `start` resumes a stack, `reload` rebuilds and rolls out named images.
  ([Real media](docs/developing/palantarr/dev-loop.md#real-media))
- **Browser tests**: Playwright against a deployed stack, signed in
  through its login, every screen's specs, part of `verify`;
  `./palantarr.sh screenshots` captures the docs' and the store's
  screenshots. ([Browser tests](docs/developing/palantarr/browser-tests.md))
- **A plugin's upstream that usually runs locally, in the store**: a
  manifest's `upstream: local` (set by the integrations for self-hosted
  tools) is carried into the registry index; the store's Helm
  instructions then end with a `networkPolicy.upstreams` peer to replace
  with the tool's address, and with the Kubernetes installer its card
  says to give one. ([Kubernetes](docs/administering/kubernetes.md#network-policies))
- **Blocklist by hand in every manager**: Movies, TV, Games and Comics
  answer `POST blocklist` (`{"id", "release", "reason"}`, for whoever
  manages plugins); the release being fetched is let go and the title
  searched again. A manager's Releases has a Blocklist on each release
  and on the one its files came from.
- **Seed goals**: a torrent grabbed is handed to its client with a seed
  goal (`download.submit`'s `seed_goal`: a ratio, minutes, or both): its
  indexer's (Torznab's `minimumratio` and `minimumseedtime`), else the
  manager's or Wanted's `seedRatio` and `seedMinutes`. qBittorrent sets
  it as the torrent's share limits. ([Shared media storage](docs/administering/storage.md#seed-goals))
- **Where a file came from, in the app**: an item's Files list says the
  release each file was grabbed from, its indexer, quality and dates.
- **The assistant chooses across types in the Inbox**: a file whose
  candidates of several media types don't settle it is put to `llm`
  with its facts and candidates, fenced as data; it may only choose one
  of them. A choice at 0.8 or more settles the file, a lesser one is
  evidence beside the candidate, and no assistant changes nothing.
  ([Inbox](plugins/inbox/docs/README.md#identifying))
- **Remote path mappings**: each manager's `remotePathMappings` (a
  client, its remote prefix, the local one) rewrites a finished
  download's path as its client reports it to where the manager sees it,
  the longest prefix first, `\` and `/` alike. A mapped path that isn't
  there is said in its history; a mapping's missing folder fails the
  storage check. ([Shared media storage](docs/administering/storage.md#remote-path-mappings))
- **Search a catalogue from the Inbox**: when none of a file's
  candidates is right, a person searches a catalogue of a type
  something imports and imports the file as the title picked, with its
  external ids and any parts. No catalogue for the type is said, not an
  error. ([Inbox](plugins/inbox/docs/README.md))
- **MangaDex**: `mangadex-integration` offers `catalogue.search` and
  `catalogue.lookup` for comics from MangaDex's public API: titles and
  aliases, years, AniList/MyAnimeList/MangaUpdates/Kitsu ids, volumes
  and chapters, covers streamed from MangaDex. No key.
  ([MangaDex](plugins/mangadex-integration/docs/README.md))
- **Delay per protocol, and global release terms**: a Palantarr
  Quality profile's `usenetDelayMinutes` and `torrentDelayMinutes`
  replace its delay for that protocol, and `preferredProtocol` adds +25;
  `rejectWords`, `requiredWords` and `formatScores` apply to every
  profile. ([Quality](plugins/palantarr-quality/docs/README.md))
- **A scan's unsure file waits for a person**: a new file a Movies, TV,
  Comics or Games library scan reads below 60, or as another title, is
  handed to the Inbox in place and asked once while unchanged; the pick
  is filed as picked. With no Inbox, it's recorded as before.
  ([Inbox](plugins/inbox/docs/README.md))
- **TV's assistant placings wait in the Inbox**: a file the assistant
  places confidently is handed to the Inbox with its season and
  episodes; TV's own proposals routes are gone.
  ([TV](plugins/palantarr-tv/docs/README.md))
- **A MangaDex link in ComicInfo**: a comic's `Web` link to a MangaDex
  title names its id.
- **A doubted import waits for a person**: a download Movies, TV or
  Comics would import that reads as another title, or as its own below
  60, is handed to the Inbox (`download.review`, `DownloadReview`) and
  imported once a person picks what it is; history says `held`. With no
  Inbox, it's imported as before.
  ([Inbox](plugins/inbox/docs/README.md#doubted-imports))
- **MeTube takes downloads**: `metube-integration` offers
  `download.submit` for media pages, through MeTube's own add.
  ([MeTube](plugins/metube-integration/docs/README.md))
- **Every server setting from Compose and the chart**: Compose's `.env`
  passes the signature checks, allowed plugin hosts, in-app plugins and the
  app's name and logo; the chart's `server` values add `verifySignatures`,
  `inAppPlugins`, `updateCheck`, `appName`, `appLogo` and `logLevel`.
  `check-config-docs.mjs` fails on a documented setting either can't set.
  ([Configuration](docs/administering/configuration.md))
- **Compose's login takes the CLI and password apps**, as the chart's
  does: `PALANTARR_AUTH_CLI=true` takes the command line's device-flow
  login (the bundled Dex registers `palantarr-cli`), and
  `PALANTARR_BASIC_AUTH_PATHS` with `PALANTARR_BASIC_AUTH_USERS` lets an
  e-reader in with a username and password.
  ([Docker Compose](docs/administering/docker.md#apps-that-sign-in-with-a-password))
- **The sidebar on small screens**: in a narrow window it's a rail of
  icons; on a phone, a drawer opened from the top left corner and closed by
  going anywhere, a tap beside it or Escape, with the page kept clear of
  the phone's bars. ([Using palantarr](docs/operating/using.md#getting-around))
- **Season-less episodes**: `palantarr-titles` reads `Ep.1`, `Episode 12`
  and `E05` as an episode with no season (`EpisodeMatch::Numbered`); TV's
  `identify` places one by its season's folder, or in the library's
  series by its episode's title (in its name or the file's own title) and
  its number counted through the seasons.
  ([TV](plugins/palantarr-tv/docs/README.md#identifying-files))
- **Release provenance**: an `ItemFile` says the `release` it came from
  (`FileRelease`: its name, indexer, quality, when it was grabbed and
  imported). Managers keep it from the grab (`Grabs::grabbed_from`,
  `Grabs::imported`) and list it on their titles' files; Radarr's file
  gives its scene name, quality and date added.
  ([Contract](docs/developing/plugins/contract.md#items-and-fields))
- **Variants on hand**: Radarr's films with a `variant` list their file as
  that variant and it in `available_variants`.
  ([Radarr](plugins/radarr-integration/docs/README.md))
- **TV's files**: a series' item lists its episode files (`files`), each
  once with the episodes it holds and the release it came from.
  ([TV](plugins/palantarr-tv/docs/README.md#brokered-integrations))
- **Games' file kinds**: a game's file says its `kind` when it isn't the
  game itself (`patch`, `update`, `dlc`, `manual`), by its extension or
  a tag of its name; a corpus, `file_kind_corpus.json`, holds it.
  ([Games](plugins/palantarr-games/docs/README.md#brokered-integrations))
- **`llm` typed**: `LlmRequest` and `LlmAnswer` in `crates/sdk`; the
  managers' assistant, TV's placements, Notifications and Reports ask with
  them, the Assistant answers with them, and conformance asks a real
  question and holds the answer to `LlmAnswer`.
  ([Assistant](plugins/llm/docs/README.md#for-other-plugins))
- **Inbox**: `inbox`, a plugin that identifies files of no known type (an
  unsorted folder, `/media/inbox` unless set) and imports them by the
  manager of their type. Each file is asked of the identifiers reading its
  kind: an `identify` offer is now tagged with the file extensions it
  reads (`palantarr_manager::blind`), Movies' and TV's video, Comics'
  comic archives. Every candidate is ranked together; the best settles a
  file at 60 or more with no other type's within 15, the rest wait on the
  **Inbox** screen, where a person picks one. A pick goes to that
  manager's `download.import` as the `Download`'s new `identified`, which
  Movies, TV and Comics file as that title rather than by the name.
  `importSettled` imports what settles itself. A cross-type corpus,
  `plugins/inbox/tests/blind_corpus.json`, runs against the real managers
  in the stack tests; confirmed imports export as `IdentifyCase`s.
  ([Inbox](plugins/inbox/docs/README.md))
- **Custom formats**: Palantarr Quality's `customFormats`, named sets of
  terms (a word or phrase, a `/pattern/`, or `resolution:`, `source:`,
  `quality:`, `codec:`, `group:` or `language:` and a value) a release's name is
  matched against, any or all of them, less excluded ones. A profile
  scores each (`formatScores`); a release's format score adds to its
  score, `minFormatScore` refuses one below it, and
  `upgradeUntilFormatScore` makes a release at the quality on hand an
  upgrade while what's on hand scores less. `release.score` takes the
  release on hand (`have_release`), which managers send from the release
  their file came from. Rejected and preferred words take terms too, and
  a profile's `requiredWords` refuse a release with none of them. A
  profile's `languages` refuse a release tagging only others;
  `palantarr-titles` reads a release's languages and group. A profile's
  `delayMinutes` holds a release until that long after it was published.
  ([Quality](plugins/palantarr-quality/docs/README.md#custom-formats))
- **Comics**: `palantarr-comics`, a native manager for comic books
  (`comic`), one record per file. It identifies a `.cbz`, `.cbr`, `.cb7`,
  `.cbt` or `.pdf` without a key: its ComicInfo.xml, its name, the folder
  its pages are in, the folders above it and its page count, through the
  manager's new `Weighed::embedded` and `path::inside`. Wanted comics are
  searched for, grabbed and imported as Games' are; `library.import`,
  `download.import` and `identify` as the other managers'. A catalogue is
  optional. `palantarr-titles` parses a comic's file or release name.
  ([Comics](plugins/palantarr-comics/docs/README.md#identifying-files))
- **Wanted hands over what it downloaded**: a finished download Wanted
  started goes, once, to the plugin offering the new `download.import` for
  its media type (Movies, TV, Games); managers no longer import a download
  naming a title they don't keep, so nothing is imported twice. With
  nothing importing a type, the wish says the file stays in the download
  folder, and a Doctor check warns. Wanted also registers again with more
  than one media type (each need was declared once per type). A plugin
  asks the broker who a call would go to (`GET /api/v1/broker/providers`).
  ([Wanted](plugins/palantarr-wanted/docs/README.md#imports))
- **Games' loop**: Games has an RSS sync, a profile's cutoff (a monitored
  game below it is cutoff unmet and upgraded, the replaced file recycled)
  and `library.import` of another manager's games, as Movies does, through
  the same code in `crates/manager`.
  ([Games](plugins/palantarr-games/docs/README.md#importing-another-managers-games))
- **RAR, 7z and audio tags read**: `palantarr-probe` lists a RAR's (RAR4
  and RAR5, `.cbr`) and a 7z's (`.cb7`) entries from their headers, and
  reads their ComicInfo.xml (a RAR's when stored); Games matches a ROM in
  either by its CRC, as in a zip. An audio file's own tags (ID3, Vorbis
  comments, MP4 atoms: title, artist, album artist, album, track, disc,
  year) and running time are a probe result; nothing identifies audio yet.
  ([Games](plugins/palantarr-games/docs/README.md#identifying-files))
- **Identified by the whole path and inside archives**: every folder above
  a file counts, nearest most, for Movies, TV and Games: `movie.mkv` in
  `Nosferatu (1922)/disc1/` is that film, `02.mkv` in `Pioneer One/Season
  1/` that episode; library roots name nothing. `palantarr-probe` reads a
  zip's or cbz's entries and ComicInfo.xml, and an MP4's own title; Games
  matches a zipped ROM to its DAT by the CRC inside.
  ([Movies](plugins/palantarr-movies/docs/README.md#identifying-files),
  [Games](plugins/palantarr-games/docs/README.md#identifying-files))
- **Picking a release in TV and Games**: a series' **Releases** (a season,
  or one episode) and a game's list every release the indexers have,
  judged, and **Grab** any of them, as Movies' do; the three share one
  implementation and one screen (`palantarr_manager::releases`).
  ([TV](plugins/palantarr-tv/docs/README.md#picking-a-release),
  [Games](docs/administering/managers.md#picking-a-release))
- **Readers pick up new titles**: Kavita, Komga and Audiobookshelf rescan
  the library holding a title that arrived (`media.available`), or with no
  `mediaRoot` every library of its type; Navidrome starts a scan. The SDK's
  `PluginEvent::arrived` and `events::libraries_holding` are the shared
  glue, Jellyfin's and Plex's included.
  ([Komga](plugins/komga-integration/docs/README.md#new-titles))
- **Scans and imports identify as `identify` does**: Movies' and TV's
  library scans and imports ask `identify.hints` and the assistant, once
  for all their files; an import's history says the film a file reads as
  when that's another.
  ([Movies](plugins/palantarr-movies/docs/README.md#identifying-files))
- **OpenSubtitles**: `opensubtitles-integration` answers `identify.hints`
  from a file's hash, which Movies and TV now send with its name: the
  IMDb and TMDB ids of the film, or the episode's series, most subtitles
  matching it name, through OpenSubtitles.com's REST API. Search only;
  needs an API key.
  ([OpenSubtitles](plugins/opensubtitles-integration/docs/README.md))
- **Quality beyond the name**: a release carries its picture's height
  (`video_height`) when its indexer knows it; the Internet Archive's do,
  so a 1080p profile takes its 1080p files and refuses its 480p ones.
  ([Quality](plugins/palantarr-quality/docs/README.md))
- **srrDB**: `srrdb-integration` answers `identify.hints`, the IMDb id
  srrDB lists for a file named as a scene release (or in a folder named
  so); Movies and TV weigh it into what they identify, held to the
  catalogue. No key. ([srrDB](plugins/srrdb-integration/docs/README.md))
- **Identify asks the assistant**: names nothing else settles (no year, a
  title several films share) are asked of `llm`, if an admin approved it,
  once a call; its answer stands only when the catalogue agrees.
  ([Movies](plugins/palantarr-movies/docs/README.md#identifying-files))
- **The chart beside other apps**: `auth.external` chains the cluster's
  own login (Traefik Middlewares, or an nginx auth-url) after the chart's
  header clearing, and requires a user; `plugins.media` mounts a media
  volume in the plugins named, as the other apps' user and group (the
  plugin chart's `mediaStorage` too); `image.pullSecrets` on every pod;
  annotations and labels on the database's claim. The default-deny policy
  selects only the release's pods, so it can share a namespace.
  ([Kubernetes](docs/administering/kubernetes.md#beside-other-apps))
- **The Internet Archive as an indexer**: `archive-org-integration`
  answers `indexer.search` with each item's files as direct links and its
  torrent, so a manager's search reaches the Archive and hands what it
  takes to the HTTP downloader or a torrent client.
- **Identify**: managers may offer `identify` (`IdentifyRequest`, many items
  per call): what each file or release is, as `Candidate`s with a
  confidence and their `Evidence`, or nothing when it isn't theirs; a
  corpus is `IdentifyCase`s. Movies offers it for films, from the name,
  the type a file's history gives, known ids and its library. TV for
  series, with the parts each file is (`s1e2`, a pack's `s1`). A
  file's `.nfo` lends its ids (`palantarr_titles::ids::from_nfo`), and
  the catalogue confirms them, or names the one title of a name and year
  (searched by title, the year picking: a catalogue finds no "Heat 1995");
  a file's running time, from its headers (`palantarr-probe`, Matroska
  and MP4, with a fuzz target), is held to the catalogue's, and a title it
  gives itself counts when it names the candidate. Movies' and TV's imports
  say in history what a file disagrees with (a 3-minute "film"). At
  search time, an indexer's ids decide whether a release is the film or
  series where they share a catalogue with it, not its name
  (`palantarr_titles::ids::agree`). Movies' library scan identifies the
  files it doesn't have yet, and TV's the series.
- **One name parser**: film and episode names are parsed in
  `palantarr-titles` (`film`, `episode`, `ids`), with their corpora and
  fuzz targets (`crates/titles/fuzz/run.sh film|episode`); Movies records
  quality in the shared labels (`Bluray 1080p`, codec `HEVC`).
- **The contract kept evenly**: Movies, TV and Readarr act on a problem
  report (search again), and Readarr looks titles up; Readarr, Komga and
  Kavita carry their catalogue ids. Catalogue schemes and download
  protocols are SDK constants (`scheme`, `protocol`, with `media-page`
  for page downloaders). A Home widget's choices can come from its plugin
  as it runs (`options_from`), grouped, and a widget that needs one
  (`required`) isn't placed automatically. The chart runs `plugins.run`
  and sets `plugins.env` by id (`server.registryIndexes` is now
  `server.pluginIndexes`, the store's own in `plugins.env.registry`),
  and CI holds the core and the generic plugins to naming no outside
  tool.
- **Libraries that keep up**: a library past its lifetime is shown while it
  refreshes, the plugin asked whether it changed (`ETag`, `304`); a plugin
  that fails shows its last good library, marked stale, instead of
  dropping out; and a plugin may say its library keeps longer
  (`cache_secs`).
- **Compose as an install**: a release ships one `palantarr-compose.tar.gz`
  (its images pinned, the login and media overlays, their config); every
  container is read-only, without capabilities or privilege gain, and
  memory-limited; the login trusts only verified emails and names no
  default admin. `PALANTARR_TAG` is required, and the local Grafana moved
  to `compose.dev.yaml`.
- **Queries on plugin storage**: a plugin asks the store for the documents
  it wants (filtered and sorted by their fields, counted, only some
  fields) with indexes it names in its manifest. Movies, TV and Games
  look up what they need instead of reading every record.
- **One quality plugin for every manager**: Palantarr Quality keeps the
  quality profiles and judges releases for Movies, TV and Games, which
  ask it which release to fetch and whether what they have is good
  enough. Their own profile and region settings are gone: set them there.
- **E-readers sign in with a password**: the chart's `auth.basicAuth` lets
  apps that can't follow the browser login (an OPDS catalog's readers) in
  with a username and password from a list the admin keeps, on the paths
  it names; browsers there still use their session.
- **A user guide for every plugin**: each plugin ships a guide for the
  people using it beside its admin guide, under Operating → Plugins, and
  CI refuses a plugin without both.
- **Plugins in any language, checked**: the contract as JSON Schema
  (`contract.schema.json`), `palantarr-conformance` to check any plugin's
  URL against it, and a plugin in Python as the example.
- **A plugin moves out in one command**: `tools/lift-plugin.mjs` lifts a
  plugin into a repository of its own, building on palantarr's published
  crates and the same bases.
- **Wanted, for anything**: the Wanted plugin keeps wishes and
  subscriptions for any media type, a catalogue's titles included, and
  grabs them as indexers publish them.
- **TV takes from the feed**: an RSS sync grabs new episodes as indexers
  publish them, between searches.
- **Open directories are indexers**: their files turn up in release
  searches, and their newest files are a feed.
- **Providers in your order**: Settings → Providers orders each service's
  providers, best first, and switches each on or off, for every page and
  every plugin asking; artwork's sources are one case of it.
- **The Doctor names a missing piece**: a plugin that can't work without
  something nobody offers (an indexer, a downloader) shows as a warning,
  and Plugin permissions marks what's required.
- **A title's files and the variants you have**: an item lists its files
  (packs and add-ons, with the parts each holds) and which variants are
  on hand; an issue 1.5 keeps its place.
- **Games pick their release**: preferred regions, best first, and terms
  never taken (Beta, Demo); wanted games are searched for hourly.
- **Movies grab new releases as they appear**: an RSS sync takes the
  indexers' latest releases for wanted films; `indexer.search` with no
  terms asks for them.
- **Pick a film's release by hand**: a film's **Releases** lists what
  the indexers found, each with its score or why it isn't taken, and
  **Grab** takes any of them.
- **Media servers see new titles**: Jellyfin and Plex refresh when a
  manager says a title arrived; with `mediaRoot`, only its folder.
- **The demo shows the plugins as they are**: its requests page, docs and
  reports are the plugins' own, made from them.
- **Every plugin's settings in `.env.example`**, and every plugin as a
  Compose service behind its profile, generated from the plugins
  themselves; a setting's example is the form's placeholder. A plugin's
  setting in `.env` is its own variable
  (`PALANTARR_RADARR_INTEGRATION_URL`, not `RADARR_URL`).
- **Screens build elements with the app's helper**: the host API's
  `el(tag, attrs, children)`, in the app and in a frame, instead of a copy
  in each screen.
- **A framed screen can import its plugin's other modules** with the host
  API's `module(path)`, as an in-app one could: the Reports page and its Home
  widget share one drawing.
- **Manage sources on the Plugins page.** The store's registries are a list:
  add or remove one, or allow a source's plugins to install unsigned, from
  **Manage sources**; each source says whether it was read, how many plugins
  it lists and who signs them. `PALANTARR_REGISTRY_INDEXES` sets them as
  comma-separated URLs.
- **A list setting can be written as text**: comma- or line-separated values
  of its first field, as an environment variable usually is.
- **The Plugins page says what each plugin is for.** Each card leads with its
  uses (library manager, downloader, indexer, media server, source,
  metadata, requests, notifications, access control, views, tools), and the
  page filters by use and by capability, installed or not. Plugins declare
  `uses` in their manifest; what they offer adds more. The registry index's
  uses, capabilities and offers are generated from the manifests, and its
  descriptions say what each plugin does in plain words.
- **A running plugin's card says whether it's signed**: signed by a trusted
  signer, signed by one the deployment doesn't trust, or unsigned, as the
  server verified it.
- **A fuzz target for the movie release parser.** `plugins/palantarr-movies/fuzz/run.sh`
  runs it in a nightly container.
- **One shape for what's being fetched, and what happened.** Managers,
  download clients and *arr wrappers answer `queue` with the SDK's
  `DownloadQueue` and `history` with its `HistoryPage`; `discover`
  providers answer `Discovered`, and its request names the lists it
  knows; `media.watched` answers `Watched`, `problem.report`
  `ProblemHandled`, `dashboard.tiles` `DashboardTiles`, and
  `catalogue.search` and `catalogue.lookup` `CatalogueTitle`s.
- **Recorded corpora hold writes.** The *arr wrappers' `media.remove` and
  `problem.report` are held to what a real Radarr, Sonarr, Lidarr and
  Chaptarr answered.
- **Movies recovers from a bad release.** A download that fails or
  stalls blocklists its release and the next is grabbed; a release can be
  blocklisted by hand.
- **A server in memory for plugins' tests.** `palantarr_sdk::testing::FakeServer`.
  Movies says a store that fails, rather than show a shorter library.
- **A release's Compose file pins its images by digest.**
- **The desktop app runs plugins' scheduled jobs.** Its embedded server
  starts like any other; its plugin port takes a token.
- **TMDB and IGDB settings from the environment, as documented.** Their
  docs and `values.yaml` name the variables the SDK reads
  (`PALANTARR_TMDB_INTEGRATION_API_TOKEN`, ...).
- **TV upgrades.** An episode below its profile's cutoff is searched
  again until the cutoff is met; an upgrade recycles the file it
  replaces, in TV and movies.
- **Finished downloads and their progress.** Download clients report a
  download the same way, with the item it was for; movies, games and TV
  import it when it finishes and show its progress meanwhile.
- **Events plugins share, typed.** The SDK's `events` names the kinds
  plugins send one another and their payloads. Sidecars are written when a
  manager says an item is available; notifications say what became of a
  request (to its owner), a problem report and a removal, and tell a
  followed item's followers only.
- **Failed writes are said.** A request sent but not recorded, or refused
  and not put back, is an error; a hosted plugin that can't be saved or
  have its signature recorded isn't installed; an unrecorded job run is
  logged.
- **Trusted signers.** A signed plugin runs in-app by default only if its
  signer is trusted: palantarr's own, or one in
  `PALANTARR_TRUSTED_SIGNERS`. The plugin list says so (`trusted_signer`).
- **A plugin's id stays where it registered from.** A stopped plugin's id
  registers again only from its URL (kept across restarts); from another,
  once an admin forgets it in the Doctor.
- **Writes from this app only.** The app's API refuses a write another
  site's page sends (`Sec-Fetch-Site`, `Origin`), and a write's body
  that isn't JSON.
- **Plugins answer only the server.** Every call the server makes to a
  plugin shows the plugin's key (`X-Palantarr-Key`), and the SDK refuses
  one without it, so a plugin can't pose as the server to another. In
  Compose, plugin containers have their own network and reach only the
  server's plugin port (`PALANTARR_UI_HOST`). A plugin calling another
  for a user passes on the permissions it has for them, not their group's.
- **Outbound requests judged by address.** A name is resolved and every
  address vetted before connecting, to those addresses only: a Wasm
  plugin's own hosts reach the public internet only, and no plugin reaches
  a link-local (cloud metadata) address by a name.
- **No DNS rebinding.** Without login, the UI answers only by an IP
  address, `localhost`, or a name in `PALANTARR_PUBLISHED_ON` (now a list;
  the chart's `server.publishedOn`).
- **The app runs only its own scripts.** `script-src 'self' blob:` on the
  app (nginx and the desktop shell); a plugin's docs keep only web, mail
  and relative links. Framed plugin screens load `frame.html`, which fetches nothing
  (behind a login, a request from its opaque origin would get the login
  page) and runs its one script by hash; a screen that never starts says so.
- **Live updates, per user.** A browser hears an event only if it's for its
  user, about an item their policies let them see, and from a plugin of the
  frontend they're locked to; events name their users with `users`.
- **LF everywhere.** Every text file is LF on every checkout, Windows
  included; CI refuses CRLF and runs the tests on Windows too.
- **The Compose stack is checked like the chart.** CI starts it on each
  commit's images and asserts it over HTTP
  (`.github/scripts/check-compose-stack.sh`).
- **Sign-in in the Doctor.** With no login and the UI published beyond this
  machine (`PALANTARR_PUBLISHED_ON`, set by Compose and the chart), it warns.
- **`check` tries the stored secrets** with `PALANTARR_SECRET_KEY` (or the
  key file a start would move from), and fails if any won't open.
- **`web.replicas`**, with a PodDisruptionBudget above 1.
- **Images you can account for.** Each published image carries an SBOM and
  build provenance; base images are pinned by digest and bumped by
  Dependabot; the chart's opt-in admission policy checks every palantarr
  image, not only plugins.
- **Backup, restore and check.** `palantarr-server backup <file|->` takes a
  consistent copy of the live database; `restore` stages one to be swapped in
  at the next start; `check` opens a copy of the data and says whether this
  build opens it.
- **The sealing key, kept apart from the data.** The Helm chart makes
  `PALANTARR_SECRET_KEY` in its own Secret (the bootstrap Job under Argo CD);
  a server given a key while `/data/.secret-key` remains seals stored secrets
  again under it and removes the file, and the Doctor warns while the file is
  kept.
- **Health checks that mean something.** The server's `/healthz` fails when its
  database doesn't answer; every chart pod has startup, readiness and liveness
  probes; the server and plugin images carry a `HEALTHCHECK` (`--healthcheck`),
  and Compose starts plugins and the web app once the server is healthy.
- **Default plugins, installed from the store.** `PALANTARR_DEFAULT_PLUGINS`
  (the chart's `server.defaultPlugins`, Compose's `.env`) names plugins the
  server installs on first start from the registries' index, through the
  wasm host or the Kubernetes installer: signed, updatable, removable. Each
  is installed once; one that can't be yet is retried, and the Doctor says
  why. Calendar, library and search by default; the desktop app adds the
  store itself. See [Managing plugins](docs/administering/plugins.md).
- **Permissions, shown at install and switchable later.** A plugin gets
  only what an admin approves of what it declares: the store shows a
  version's permissions as toggles before installing it, and its details
  list each with Approve/Revoke. A refusal names the permission
  (`ErrorBody.permission`); plugins get it as `PermissionDenied` from the
  SDK, and the app offers the approval.
- **Movies and TV import any manager's library.** Their import asks
  whichever plugin exports films or series (`catalogue.export`; Radarr's
  and Sonarr's integrations do) rather than calling Radarr or Sonarr
  themselves, so they no longer keep a URL and key for them. `POST
  /v1/app/import` replaces `migrate/radarr` and `migrate/sonarr`.
- **Plugin cards show what a plugin provides as chips.** One chip per kind
  (its media types, `capabilities ×4`, `widgets ×5`), the same height on
  every card; click them for the names.
- **How proven each plugin is.** Project status gives each plugin a
  maturity: a prototype, tested against its real upstream, tested in the
  deployed stack, or in use.
- **Ask with a downloaded model.** An admin can choose a model for browsers
  without their own: Ask downloads it once and runs it on the GPU, and only
  the titles it suggests leave the device.
- **Mobile builds in CI.** Every push builds the Android APK, and the app's
  Rust for iOS.
- **An Android build.** `./palantarr.sh android` builds the app for
  Android in containers: a debug APK that opens your server, as the desktop
  app does.
- **Ask on this device.** Where the browser has a model of its own, Ask
  can run on it: your description stays in the browser, and only the titles
  it suggests go to palantarr's search.
- **A signed plugin's screens may reach what they declare.** A manifest's
  `connect` lists the https origins its screens fetch from; a signed
  plugin's framed screen may reach those and nothing else, and an
  unsigned one's still reaches nothing. Shown on the plugin's page.
- **The command line signs in itself.** `palantarr login` uses the OAuth
  device flow: approve a code in any browser. The chart's
  `auth.bearerTokens` lets the login proxy take its tokens; the bundled Dex
  is ready for it.
- **The login behind Traefik.** `ingress.controller=traefik` wires the
  chart's login with Traefik Middlewares instead of nginx's annotations, so
  k3s's default ingress works out of the box.
- **A command line.** `palantarr` reads the server from a terminal: health,
  who you are, search, the library, the calendar, the plugins and the
  Doctor, as tables or JSON; and any plugin's own endpoint (`app`), which
  is how it makes requests.
- **Your own icon for a media type.** Your settings: choose an image for any
  media type, shown over its plugin's; Reset brings the plugin's back.
- **Kapowarr.** A Kapowarr's comic volumes: library, issues, release
  calendar, ComicVine search, requests, queue, history and removal. Mylar3's
  series now carry their ComicVine id too, so the same series from either
  merges.
- **Mylar3.** A Mylar3's comic series, with their issues: library, on-sale
  calendar, ComicVine search, requests, history and removal.
- **Readarr.** A Readarr's books, as `book` or `audiobook` (one format an
  instance; run two for both): calendar, library, search, requests, queue,
  history and removal.
- **The desktop app opens other servers with their login.** Choosing a
  server opens its own page in the window, so a login in front of it works
  as in a browser. The app reopens it on launch, and **Switch server** goes
  back to choose.
- **The assistant places what the TV parser can't.** With `renameAssist` on,
  download files the parser can't place are asked of the assistant. A
  confident answer becomes a proposal that an admin accepts or rejects, and
  nothing moves before that. No file is asked about twice.
- **Native Movies and TV managers, and a TMDB catalogue.** `movies` and
  `tv` parse release names (episodes and season packs for TV), choose by
  quality profile, import finished downloads, and migrate from Radarr and
  Sonarr; `tmdb-integration` searches and looks up films and series for
  them, with release dates and artwork.
- **Budgets for the assistant.** A connection can have a daily token cap
  (`dailyTokens`, counted from what the provider reports); once spent, tasks
  fall back to the next connection, and one whose use can't be read is
  skipped. `userDailyAsks` caps each user's questions a day.
- **The Doctor, explained.** With the assistant installed, the Doctor page
  has **Explain the problems**: the failing checks, with secrets taken out
  of their messages, explained in plain English with likely fixes. Generic
  pieces: a `doctor.panel` shell slot, and `GET /api/v1/doctor` on the
  plugin port (`host.doctor()`).
- **Summarised digests.** The notifications plugin can open each digest with
  a two-sentence summary from the assistant (`summarizeDigests`, off by
  default). It asks the `llm` capability through the broker with the events
  fenced as data; without an assistant, or if it fails, the digest goes out
  as it was.
- **Reports drafted from plain English.** With the assistant installed, the
  Reports view takes a description and drafts it as a new, unsaved report to
  preview and save. The reports plugin asks the `llm` capability through the
  broker (it declares the need), sending the report shape and the fields
  there are; without an assistant, the box isn't shown.
- **Recommendations from the assistant.** Ask's **Recommend** suggests what
  the library doesn't have yet, going by what it does (as the user can see
  it, policies applied): titles already there are left out, and each idea
  is found through palantarr's search. The library goes to the model as
  fenced data. A `tasks` setting turns Ask's search and recommendations on
  or off.
- **An optional assistant plugin (`llm`).** It connects to language models
  (any OpenAI-compatible API, such as Ollama, llama.cpp, vLLM or OpenAI, or
  Anthropic's), each tested from its settings, and routes each task to the
  connections that serve it, falling back in order. Its **Ask** view turns a
  description in your own words into suggested titles, each looked up in
  palantarr's own search, so results are real and filtered by your
  policies. It offers the `llm` capability through the broker, and a
  groups setting decides who may ask. Manifests gain `prompts` (starter
  prompts an assistant offers; the demo books plugin has one), and the
  host gains `me()`.
- **Updates and uninstalling on the Plugins page.** A card shows when its
  registry has a newer version than the one running (compared number by
  number), with an Update button, and every installed plugin not built in
  has Uninstall; both give the commands to run until palantarr installs
  plugins itself. The page remembers what it has seen running, so an
  installed plugin stays listed when it stops or no registry can be read,
  until it's forgotten. The State filter gains "Update available".
- **Age ratings from Radarr and Sonarr.** Their items and calendar entries
  carry the certification as `age_rating` and a mapped `min_age` (the
  tables are on their pages), and they look items up by id, so age limits
  apply to their films and series and to requests for them. Chaptarr and
  Comicarr have no ratings, so their items are unrated. The demo books
  plugin's fills ask the policies before counting or listing.
- **Requests are checked against the policies.** A user can't request
  what a policy (an age limit) hides from them: the server asks before a
  request reaches its plugin, with the item's rating from that plugin (the
  new `lookup` capability, `GET /v1/items/{media_type}/{id}`; the demo
  plugins have it), and the requests plugin asks before it keeps one
  (`POST /api/v1/plugins/{plugin}/requests/allowed`).
- **One search.** The search box (Ctrl K) searches: it shows what the
  merged search finds as you type (the same call the Search page makes, so
  the two agree), places to go to apart, and "View all results" always
  last, even with nothing found. Search has no sidebar entry. Views gain
  `unlisted` (no sidebar entry) and `search_results` (the view "View all
  results" opens).
- **Policies, and age limits.** A plugin with the new `policy` capability
  decides which items a user may see; the server applies every policy to
  every merged answer (library, page, counts, search, calendar), for users
  and for plugins acting for them, and fails closed. Items and calendar
  entries gain `min_age` and `age_rating`. The built-in
  `age-restriction` plugin (off until turned on) is the first: an admin
  sets a limit per group and per user (a maximum age, unrated hidden,
  media types hidden). Plugins reach `POST /api/v1/policy/check` and
  `GET /api/v1/users` on the plugin port.
- **The contract reference**, generated from `crates/sdk` (every type,
  field by field, from its JSON Schema: the `schema` feature), in
  `docs/developing/plugins/reference.md`. A test fails when it's out of
  date; CI runs it.
- **The plugin store.** Official plugins, available and planned, are listed
  in one YAML registry index (`registry/index.yaml`, with icons), which
  replaces the hand-kept list. The built-in registry plugin reads it, and
  any other registries an admin adds, and shows them as the Plugin store:
  cards filtered by kind, status and media type, each marked running here,
  built in, installable (with Helm and compose instructions) or planned.
  `palantarr-plugin-registry check` validates an index; CI runs it.
- **The Library's root is everything.** Every media type together, with a
  chip per type (and its count) to narrow it, a plugin picker, grouped by
  type; filters show how many items each value has. The server cuts the
  merged library into pages (`GET /api/v1/library/page`, and
  `libraryPage` for plugins' screens), so the app no longer loads whole
  libraries; "Show more" fetches the next.
- **Settings, split by whose they are.** Settings is this window's: the
  server, with a status line (connected with its version and who you are;
  unreachable and why; not a palantarr server; signed out; a version
  mismatch), tested as an address is typed, and About. Your settings opens
  from the user entry: picture, start page, export and import, plugins'
  sections, sign out (and acting as a user where there's no login). Users
  is its own page, for admins. Plugins' settings stay on each plugin's
  page.
- **The logos, everywhere.** The full logo in the app's sidebar and on the
  landing page (as SVG), the globe as the favicon (SVG, with PNG, touch
  icon and ICO fallbacks) and the desktop app's icons (PNGs, ICO, ICNS).
  All generated from `assets/logo.svg` and `assets/logo-orb.svg` by
  `assets/icons.sh`; the placeholder PNGs are gone.
- **Demo labels say demo.** The demo books plugin's view is "Book notes
  (demo)", its Home stat and item panel likewise.
- **Built in isn't on.** Each built-in plugin ships on or off: library,
  calendar and search on; requests and reports off until an admin turns
  them on, on the Plugins page (`/api/v1/builtins`). Turned on, it starts at once; turned off, it
  stops and leaves the registry and the Doctor, and what it kept stays.
  `PALANTARR_BUILTINS_OFF` still keeps one off whatever is stored.
- **Integrations say so.** The plugins that wrap an outside tool are now
  `radarr-integration`, `sonarr-integration`, `chaptarr-integration`
  and `comicarr-integration`: folder, id, image, values and docs page.
  Their environment is `PALANTARR_<TOOL>_INTEGRATION_*` (was
  `PALANTARR_<TOOL>_*`). Nothing outside an integration names
  an outside tool any more (CLAUDE.md principle 1).
- **NetworkPolicies, tested.** `verify` probes them from inside the
  cluster where they're enforced (an unlabelled pod blocked from the
  server, a plugin and the web app; a plugin kept to the plugin port; the
  web app let through), and says so where they aren't.
  `PALANTARR_MINIKUBE_CNI=calico` starts a profile that enforces them; the
  policies pass there as shipped. Each profile now has its own ingress
  forward.
- **Comicarr plugin.** [Comicarr](plugins/comicarr-integration/docs/README.md)'s series as the
  `comic` and `manga` media types: issues on sale in the calendar (week
  by week), the library by content type, ComicVine search, and requests
  that add a comic series. Reads with the API key; signs in (and again when
  the session lapses) for the rest. Its own image, chart values, compose
  profile, and `COMICARR_URL` in `palantarr.sh up`.
- **Chaptarr plugin.** [Chaptarr](plugins/readarr-integration/docs/README.md)'s ebooks and
  audiobooks as the `book` and `audiobook` media types: releases in the
  calendar, the library with each format's fields, search through its
  lookup, and requests that add a book in the asked-for format with that
  format's profile and folder. Its own image, chart values, compose
  profile, and `CHAPTARR_URL` in `palantarr.sh up`.
- **Sonarr plugin.** [Sonarr](plugins/sonarr-integration/docs/README.md)'s series as the
  `series` media type: episodes airing in the calendar, the library with
  its fields, search through Sonarr's lookup, and requests that add a
  series and search for its episodes. Its own image (`plugin-sonarr-integration`),
  chart values, compose profile, and `SONARR_URL` in `palantarr.sh up`.
- **Reports.** A built-in [reports](plugins/reports/docs/README.md) plugin
  (over the plugins' data): series over the merged
  library or calendar, counted, totalled or averaged, grouped by any field
  or by week or month, filtered; drawn as a stat, bar, pie, line, table or
  text, with a live preview and a CSV download. Built-in templates for
  everyone; each user's own kept in the plugin's storage.
- **The library moves out, with its toolbar.** The Library is the built-in
  [library](plugins/library/docs/README.md) plugin's view: each media type's size,
  and a type's library as covers or a table, with a filter, sort and group
  toolbar over the fields its plugins declare, kept per type; an item opens
  in the app's inspector. Views gain `by_media_type`: the sidebar lists
  every media type under such a view. The shell's `#library` and `#type`
  pages are gone.
- **Search moves out.** Search is the built-in
  [search](plugins/search/docs/README.md) plugin's view; its rows carry other
  plugins' row actions, placed through the new `host.slot(id, context)`
  (in the app only), and a result opens in the app's inspector through
  `host.showItem(item)`. The shell's `#search` page and its "Find more"
  links are gone.
- **The calendar moves out.** The Calendar is the built-in
  [calendar](plugins/calendar/docs/README.md) plugin's view, on EventCalendar
  5.18.1 (MIT, vendored in `plugins/calendar/vendor`): a month grid or a
  list, an entry opening in the app's inspector. The shell's `#calendar`
  page is gone. The host API gains `params` (a view's route parameters)
  and `showEntry(entry)`.
- **Home's tiles move out.** Library sizes come from a built-in
  [library](plugins/library/docs/README.md) plugin and the week ahead from a
  built-in [calendar](plugins/calendar/docs/README.md) plugin; Home keeps its
  health and plugins tiles. The contract gains the `stats` fill kind
  (several tiles from one fill, in `home.widget`), `at` on list items,
  and `MediaTypeView` / `LibrarySummary` in the SDK, with
  `host.media_types()` and `host.library_summary()`.
- **Requests move out, with approval.** A built-in plugin,
  [requests](plugins/palantarr-requests/docs/README.md): a user's request waits for an
  approver unless `autoApprove`; an approver's goes straight through.
  Its view, Home tiles and Request buttons come through the contract;
  `/api/v1/requests` is gone. The contract gains `needs` on views and fills, the
  `item.row_action` slot, the item's title, image and `in_library` in a
  fill's context, `GET /api/v1/plugins` and
  `POST /api/v1/plugins/{id}/requests[/status]` on the plugin port, and a
  key `prefix` on storage listings.
- **Built-in plugins.** The server starts the plugins compiled into it on
  loopback ports in its own process, registered like any other
  (`builtin` in `/api/v1/plugins`). Their screens run in the app
  (`in_app` in `/api/v1/contributions`); an outside plugin can't take
  their ids; `PALANTARR_BUILTINS_OFF` turns them off. Screens reach the
  host API as `this.palantarr`, framed or not. The SDK can run several
  plugins in one process (`runtime::bind`, `Bound::serve`).
- **Checks plugins register.** Registration records a plugin's Doctor
  checks (`plugin:`, `plugin-config:`, `plugin-check:`), so one that stops answering fails ("not heard
  from since") instead of vanishing, until an admin forgets it. Plugins
  declare their own `checks`, answered at `GET /v1/checks/{id}`, always a
  warning. The Doctor's fixes run at `POST /api/v1/doctor/fix/{id}` (a new
  `run_fixes` permission, admins'), with a button in the app.
- **Plugin settings.** Plugins declare `settings`; each resolves from the
  plugin's environment (`PALANTARR_<PLUGIN>_<SETTING>`), then what an admin
  stored, then its default (`Resolved`, in the SDK). Secrets are sealed
  under `PALANTARR_SECRET_KEY` (chart: `server.secretKey`, generated and
  kept) and never reach the browser. Plugins fetch their stored settings
  when the registration answer's `settings_version` changes, and report
  where each comes from. Unconfigured plugins are left out of merged views,
  named, and flagged by the Doctor. Admins edit them in the plugin's
  inspector.
- **Radarr on declared settings**: `PALANTARR_RADARR_INTEGRATION_URL`,
  `PALANTARR_RADARR_INTEGRATION_API_KEY`, ... replace `RADARR_URL`, ...; it starts
  without them and waits to be configured.
- **Users and groups.** Users are recorded as they're seen, in `admin`,
  `user` or `guest`; the server checks a
  permission on every request (`Can<...>`), and tells plugins the user's.
  Admins come from `PALANTARR_ADMINS` (chart: `server.admins`), else the
  first to sign in; the Doctor shows who. `/api/v1/users` for admins, and
  a Users section in Settings. The app hides what a group may not do; a
  guest's settings last for the session.
- **Plugins' screens in the app.** Views appear in the sidebar (`#view`);
  fills in Home, the item inspector and Settings. Stats and lists the app
  draws; views and component fills run in a sandboxed frame (no origin, no
  network) with the host API (`window.palantarr`). Plugins serve
  `/v1/ui/...` and `/v1/app/...`; the server passes them through for the
  user. The demo books plugin adds a Shelf view, a Home stat and an item
  panel.
- **Plugin storage**: on the plugin port, `/api/v1/store/plugin/...` (the
  plugin's own documents) and `/api/v1/store/user/...` (what it keeps for
  the user it was called for), with `If-Match` / `If-None-Match` versioned
  writes and paged lists. SDK:
  `host.store()`, `host.user_store()`, `Expect`.
- **Slots and fills** replace `widgets`: a plugin fills named slots (the
  shell's `home.widget`, `settings.section`, `item.panel` and
  `item.action`, or a plugin's own `<plugin>.<name>`) with a `stat` or
  `list` the shell draws from `GET /v1/fills/{id}`, or a `component`. The
  server checks fills against the shell's slots, merges them
  (`/api/v1/contributions`) and fetches fill data for the user
  (`/api/v1/fills/{plugin}/{id}`).
- **The plugins' own port, keys and grants** (the Roadmap's plugin-facing
  API). The server listens on 8080 for the app and on 8081 for plugins,
  which register there (no longer on 8080) and get a key each. Every call
  the server makes to a plugin for a user carries a ten-minute grant; with
  its key and that grant, a plugin may use the merged calendar, library and
  search as that user, and is left out of what it asks for. The login
  proxy's headers count on 8080 only, closing a hole where any plugin could
  claim to be any user. SDK: `runtime::caller()`, `runtime::host()`, the
  merged answer types. Chart, NetworkPolicy and compose point plugins at
  8081.
- **Contribution points** (additive in `v1`): a manifest may declare
  `views` (a sidebar entry and the web component behind it) and `widgets`
  (tiles on Home). The server checks every manifest (`Manifest::problems`)
  and refuses a bad one with the reasons, and merges contributions in the
  order shown (`/api/v1/contributions`). `Manifest` has a `Default`. The
  Roadmap is rewritten around "everything is a plugin".
- **Home and a new sidebar**: Home (the default page: health, plugins,
  each library's size, the week ahead, your requests), then Library with a
  child per media type, Calendar, Search and Requests, each with the app's
  own icon; a media type with no icon of its own gets a generic one.
  `/api/v1/library/summary` counts each library. Your picture, chosen in
  Settings, beside your name.
- **Two demo plugins instead of one**: `demo-books`, and
  `demo-manga-comics` (one plugin offering two media types, manga with a
  field of its own). `palantarr.sh up` removes the old `demo` release.
- **The contract's `library`, `search` and `request`** (additive in `v1`).
  Media types carry an icon (a `data:` URL) and the fields their items
  have (text, number, date, enum, tags, rating), merged across plugins by
  id. The server merges every plugin's library and search, failures beside
  results, and keeps each user's requests, brought up to date by their
  plugin (`/api/v1/library`, `/search`, `/requests`).
- **Both plugins do all of it**: the demo plugin from a made-up
  catalogue, Radarr through its own API (adding a requested film, with
  `RADARR_QUALITY_PROFILE` and `RADARR_ROOT_FOLDER`, and searching for it).
- **The app**: a library page per media type (covers, or a table of the
  plugins' fields), Search and Requests pages, media-type icons in the
  sidebar, demo fixtures recorded from a real server.
- **Storage** (`crates/store`): SQLite on a volume (`PALANTARR_DATA_DIR`,
  `/data` in the image; a PVC in the chart, a volume in compose), with
  its schema built in. Per-user settings (`/api/v1/settings`), exported and
  imported as a file; the page the app opens on is the first setting. A
  requests table, for the `request` capability. Two Doctor checks: the
  store answers, and it's on disk. The local stack seeds two users.
- **The app, Linear-styled.** Plain HTML/JS, no build step:
  calendar grouped by day with an inspector, a page per media type, plugins,
  Doctor, ⌘K search, embedded documentation, update nudge, demo mode with
  date-shifting fixtures, a landing page for GitHub Pages.
- **Doctor**: health checks over the server and every live plugin
  (`/api/v1/doctor`), and a health light in the sidebar.
- **`/api/v1/health`** with the build's version and commit; UI errors are
  logged by the server (`/api/v1/client-error`).
- **Documentation** in `docs/`, also in the app.
- **Repository hygiene**: cargo-deny, cargo-audit, a pre-push hook, a release
  profile.

### Changed
- **An error stays until it's closed**, where it was gone in three seconds.
- **What a plugin has to download is approved where it's needed**: an admin
  opening a title is asked there and then, with its size and source, where
  they were sent to the Plugins page.
- **Covers keep their own shape**: a square box, album or audiobook, or a wide
  picture, is shown whole where it was cropped to a book's shape.
- **All … in the sidebar opens in place**: every genre, platform or publisher
  is listed under its library, and **Show less** puts them away again, where it
  went to the library grouped by them.
- **Libraries are listed by genre in the sidebar**: books, audiobooks,
  podcasts, manga and music, as films and TV are, not by author or artist,
  which stay filters. Project Gutenberg's and the Internet Archive's subject
  headings are `subject`, not genres.
  ([The contract](docs/developing/plugins/contract.md#browsing-a-library-by-a-field))
- **The chart's login names its trusted proxies**: `auth.oauth2Proxy.trustedProxies`
  (the ingress controller's or gateway's pod range) is required with
  login on, so oauth2-proxy trusts `X-Forwarded-*` only from there.
  Compose's login runs the same oauth2-proxy and alpha config as the
  chart, passing your picture too. ([Users and login](docs/administering/users-and-login.md))
- **A plugin not set up isn't one that didn't answer**: every merged
  view's notice (Library, Calendar, Search, Discover, Services, Requests)
  says "<name> isn't set up yet", with a **Settings** button for an
  admin and "an admin sets it up" for anyone else, apart from the
  sources that didn't answer (See the Doctor). A failure says why in
  `kind` (`not_set_up`; none for didn't answer), added to the contract
  with a default. ([Writing a plugin](docs/developing/plugins/reference.md))
- **Dashboard is Services**: the board of service links is named for what
  it shows (sidebar, page, Home widget, premade frontend at `#f/services`),
  so it isn't taken for Home. Empty, it offers an admin **Add a service**
  and names the plugins that add tiles (or **Find one**); a plugin that
  gave none is named, one not set up with a **Settings** button for an
  admin. ([Services](plugins/dashboard/docs/README.md))
- **Everything by media type, through one rule**: a plugin is called
  only where it offers the capability for the media types asked, is set
  up and is switched on. A screen opened for a media type reaches that
  type's plugins only, an item's slot only its type's fills, a manager
  only its own downloads; a policy is asked only about the types it
  covers, and one that can't answer hides those alone. A user is
  notified only of what they'd hear live.
  ([Plugin API and policies](docs/developing/plugins/plugin-api-and-policies.md))
- **Every image through palantarr**: a plugin's items, discover lists and
  calendar entries name their images as its own `/v1/images`
  references, streamed through the server; none links an upstream's
  image. ([Artwork](docs/developing/plugins/contract.md#artwork))
- **Quicker starts and loads**: the Wasm host keeps each compiled plugin
  under a seal of the deployment's key and loads several at once; a
  plugin's UI and doc files answer `304` to a matching `ETag`; one item's
  answer reads that item, not the whole library.
- **Behind a login, the user's headers count only beside a secret**: the
  web app sends `X-Palantarr-Login` (`PALANTARR_LOGIN_SECRET`) with what
  it passes on, and the server takes `X-Auth-Request-*` only with it, and
  won't start behind a login without one. The chart makes it; Compose's
  login overlay needs `PALANTARR_LOGIN_SECRET` in `.env`.
  ([Security](docs/administering/security.md#users))
- **TV upgrades by its profile**: whether an episode is below its
  cutoff, and whether a release upgrades it, is its quality profile's
  verdict (`release.score`), as for films; TV's own ranking is gone.
- **One XML reader**: Newznab / Torznab, YouTube and Project Gutenberg
  read their feeds with `palantarr-xml` (`crates/xml`, on `quick-xml`).
  An answer that isn't well-formed XML (cut off, or an HTML error page)
  is now an error that says so, where it read as no or fewer results.
- **`content_rating`**: an item's, a calendar entry's and a policy
  item's `min_age` and `age_rating` are one `content_rating`
  (`ContentRating`: `min_age`, `label`), who an item suits whatever its
  media type. The server passes it on and no longer compares two: a
  merged item takes its primary's, as any other value.
  ([Policies](docs/developing/plugins/plugin-api-and-policies.md#policies))
- **Hardened by default**: a server that keeps data refuses to start
  without `PALANTARR_SECRET_KEY` or `PALANTARR_SECRET_KEY_FILE`, never
  keeping its sealing key beside the data (the chart and Compose give
  one; the desktop app keeps its own); one given no plugin token makes one
  for the run, so no outside plugin registers unasked; and `auto`
  signature checks refuse an unsigned install that isn't a local build
  unless its source allows unsigned installs. The chart's server waits for
  its Secrets. ([Security](docs/administering/security.md))
- **Without login, the server listens on this machine alone**: unset,
  `PALANTARR_UI_HOST` is `127.0.0.1`, and every interface only with
  `PALANTARR_REQUIRE_AUTH`. The chart sets `0.0.0.0`, Compose names its
  network as before. ([Configuration](docs/administering/configuration.md))
- **A merged view answers within 20 s**: its fan-out, policies and
  artwork share one deadline (each plugin's own 15 s still stands), and
  an artwork source that fails or runs out of time is named among the
  view's failures, the items keeping their own images.
- **Back sooner after a restart**: a server that starts asks the plugins
  it knew to register at once (`POST /v1/registration`), and merged
  views name a known plugin that isn't registered among their failures.
  `backup -` and `restore -` pass the database through a buffer at a
  time. A released chart names its images by digest; CI runs `verify`
  on each commit's images, and it restores a backup. The admin docs back
  up the sealing key and check the data before an upgrade.
- **A plugin token by default**: the chart makes the token plugins
  register with and keeps it, as it does the sealing key; the local
  stack's known token is gone. Telemetry's service names are each
  binary's own (the chart and Compose no longer override them).
- **Fewer, quicker asks**: the boot reads `/settings` and `/me` once each
  (six times each before), and the same request made twice at once is
  sent once. A plugin's own Doctor checks are asked once a minute however
  many tabs poll, and again on opening the Doctor (`?fresh=true`).
  Artwork lookups are one map read per library and their references last
  15 minutes; TMDB is asked up to eight things at once, finds an outside
  id once, and a discover list it fails leaves the others. Radarr, Sonarr
  and Lidarr are asked for one title by its id; the dashboard pings its
  tiles at once; Games hashes ROMs a chunk at a time off the runtime. CI
  cancels superseded runs, skips the Rust for a docs-only change, and
  keeps its dependency cache.
- **Network policies both ways**: the chart refuses everything in its
  namespace unless a component is allowed it, in and out. A plugin reaches
  the server, DNS and the public internet, not the cluster, the LAN or a
  metadata address; `networkPolicy.upstreams` lets it reach more (a NAS,
  the telemetry collector). The server reaches plugins, the public internet
  and, with the installer, the Kubernetes API; pods the installer makes
  get the same policy. `verify` on Calico shows both directions hold.
- **Written once**: a plugin pod is one template, so pods the server
  installs gain probes, a NetworkPolicy and resources; the desktop app
  starts its server as the server does (trusted signers, recalled plugins,
  startup checks); `compose.media.yaml`, the values files' media examples
  and the plugin READMEs' settings tables are generated from the
  manifests; settings changed in two places at once no longer lose one.
  For plugins, the SDK gains `DownloadWatch` (a client's download events),
  `downloads::submit`, `asset_parts`/`AssetSource`, `byte_size`,
  `decode_component`, `CheckOutcome::configured`, `Field`'s `unfiltered`,
  `unsorted` and `ungrouped`, and `testing::Upstream::serving`;
  `crates/manager` the managers' catalogue merge, profile ask and queue row.
- **One import for every manager**: `library.import` takes a
  `LibraryImportRequest` and answers a `LibraryImportReport` (each title's
  id, action, profile and episodes) for films and series alike; Movies'
  `profile_mappings`/`sample_titles` and TV's `series`/`episodes_imported`
  and `default_quality_profile` are gone (`default_profile`). Re-importing
  an unchanged film leaves it unchanged.
- **palantarr's own managers, downloader, indexer, requests and catalogue
  say so**: `palantarr-movies`, `palantarr-tv`, `palantarr-games`,
  `palantarr-wanted`, `palantarr-requests`, `palantarr-http-download`,
  `palantarr-http-directory` and `palantarr-opds` (ids, images, folders),
  beside the `<tool>-integration`s. Sidecar metadata is now Palantarr NFO
  (`palantarr-nfo`, `PALANTARR_NFO_*`).
- **One switch for .nfo and artwork files**: installing Palantarr NFO
  writes them beside every imported title, episodes included. Movies',
  TV's and Games' "Write .nfo sidecars" and its own
  "Auto-write on media events" are gone.
- **The store says how far each plugin is proven**: in use, tested
  against its upstream, tested in the deployed stack, or a prototype,
  instead of calling every plugin available.
- **Images build the workspace once**: every image copies its binary from
  one build, and an edit to docs, the web app or a test corpus no longer
  recompiles them.
- **The native managers say they're palantarr's**: Palantarr Movies,
  Palantarr TV, Palantarr Games and Palantarr Wanted.
- **The Plugins page is grouped** by what each plugin is for, each group
  collapsible.
- **Downloads go by protocol**: indexers and Usenet clients say `nzb`, a
  magnet link goes to a client offering `magnet` (qBittorrent), and the
  HTTP downloader takes `https` too.
- **TV and games say when their store fails**, as movies do, rather than
  showing an empty library.
- **One list of what a plugin offers**: calendar, library, search,
  requests, lookup, policy, artwork and assets are services in a plugin's
  `offers`, like everything else, answered at
  `POST /v1/capabilities/{service}`; the manifest's `capabilities` and
  their own endpoints are gone. A plugin can need a library the way it
  needs an indexer.
- **One plugin for Readarr and Chaptarr**: `readarr-integration` takes
  `flavour: chaptarr`; `chaptarr-integration` is gone.
- **A removal keeps the files unless it asks.** `media.remove` without
  `delete_files` keeps them everywhere (the *arr wrappers deleted them); an
  approved removal request asks, and the managers recycle them. Its answer
  is a `TitleRemoved`.
- **Compose keeps the sealing key apart from the data**, in its own
  `secret-key` volume (`PALANTARR_SECRET_KEY_FILE`); an existing
  `/data/.secret-key` moves there on the next start.
- **Nothing is built into the server.** Calendar, library, search and the
  plugin store (registry) are ordinary plugins, each with an image and a
  wasm component. The chart runs the store as a pod in every release, and
  the defaults as pods when nothing can install them. Compose runs it as a
  service. The desktop app bundles no plugins and installs them on first
  start (none until it's online). Removed: `PALANTARR_BUILTINS_OFF`,
  `/api/v1/builtins`, the built-in toggles, the `palantarr_builtins_state`
  metric, `builtin` in `/api/v1/plugins`, install kind `builtin` and the
  index's `built_in`.
- **No plugin is trusted for being the deployment's.** Its screens run in
  the app when it's signed or an admin says so, and it acts with a
  permission only when an admin approved it, as for any other plugin.
- **A capability another plugin offers is refused until approved.** The
  broker's `auto` policy is gone, with `PALANTARR_INTER_PLUGIN_GRANTS`,
  `PUT /api/v1/broker/policy` and `policy`/`policy_locked` in
  `/api/v1/broker/grants`: every declared need waits for an admin, like an
  acting permission. **Settings → Plugin permissions** lists them all.
- **The server's tests use fake plugins.** Real plugins through a real
  server are tested in `tests/stack`.
- **The store's schema is one file**, changed in place until a release; a
  local stack's data is reset when it no longer fits (`./palantarr.sh down`
  then `up`, or the desktop app's data folder).
- **Migrations are LF everywhere.** A commit deploy exported them with
  CRLF endings (Git on Windows), so their checksums no longer matched the
  database's and the server wouldn't start. The export now takes the
  repository's bytes, `.gitattributes` pins migrations to LF, and a test
  fails on a migration with CR in it.
- **The local stack follows every commit.** A post-commit hook redeploys it
  in the background after each commit to `main` (`./palantarr.sh deploy`),
  built from the commit rather than the working tree; commits that land
  together deploy once, and with minikube stopped it does nothing. The
  lock now records its run's pid: it held a literal `$` before, so every
  lock read as stale and none refused.
- **Plugins is the plugin store.** The sidebar's one Plugins entry opens
  the registry plugin's store, with what's installed here first: each
  card's state (running, not heard from, starting, off, and a built-in's
  default when it differs), what it provides (media types, capabilities,
  views, widgets), where it runs, when it was last heard from, its
  settings, and a built-in's on/off; then the registries' listings. A
  State filter joins kind, status and media type. A view declares
  `plugins_page` to be the Plugins page; with none (the registry plugin
  off), the app shows its own table of the same, one row per plugin, so
  plugins can always be managed. Plugins can read the live plugins and
  the built-ins, and switch a built-in, for an admin; the host API gains
  `showPlugin(id)`.
- **`palantarr.sh` runs one at a time per profile**: `up`, `verify` and
  `down` take a lock, and a second run refuses instead of replacing the
  first one's pods and port-forwards mid-check. The age-restriction check
  no longer assumes a fresh store: it limits only verify@'s own account,
  against the version it reads, and removes the limit afterwards.
- **The docs, by reader.** `docs/using` (Compose, Kubernetes, security,
  troubleshooting), `docs/developing/plugins` (overview, the contract,
  settings and storage, Rust) and `docs/developing/palantarr` (the dev
  loop, architecture). RUNNING and PLUGINS are split
  across them; every link moved with them, and CI checks that relative
  links resolve. The in-app viewer follows `../` links any depth.
- **A Dockerfile per app, in its folder.** `crates/server`, each plugin and
  `web` have their own, on shared bases in `deploy/docker` (toolchain,
  the workspace's dependencies, runtime), built in order by
  `docker-bake.hcl`: a plugin folder can move to its own repository with
  its Dockerfile. The root `Dockerfile` is gone. `./palantarr.sh build`
  builds every image; compose no longer builds (`./palantarr.sh build`,
  then `docker compose up`). The Rust version is pinned in
  `rust-toolchain.toml` alone.
- The desktop app moved to `desktop/` and serves `web/` directly.
- User ids are lowercased.
- **Names any medium can use.** `media.watched` is `progress`, and says
  how far into a title someone is, not only whether they finished it;
  `movies.import` and `tv.import` are `library.import`; a title's
  `.nfo` and artwork are one `sidecar.write`.
- **One `queue`.** `download.queue` is gone: download clients answer
  `queue` (a `QueueRequest`), and managers read their downloads from it.
- **A second Radarr is a second copy of the plugin.** The Radarr plugin's
  "Additional Radarr instances" list is gone: run another copy with its
  own id (`PALANTARR_PLUGIN_ID`, the chart's `pluginId`) and set its
  `variant` (`4k`), and the same film from both shows once with both
  variants. Every plugin works this way.
- **Games' wanted search says how many it skipped**, as movies' does.

### Fixed
- **A damaged page of a zipped comic isn't shown as if it were whole**.
- **An encrypted disc has no Retry**, which could never have worked.
- **A video whose cover couldn't be saved says so** in the scan's outcome.
- **A comic series' cover that couldn't be saved says so** in its history.
- **Discs, GameCube and Wii games play on Kubernetes** (the main chart): the
  plugins had no folder to write in and too little memory, whatever their own
  values asked for. The managers, rclone and yt-dlp get their own memory too.
- **So do those installed from the store on Kubernetes**: each gets the folders,
  shared memory and memory the chart gives it, and `plugins.pods` gives them to a
  plugin of your own. One that needs what it isn't given is refused, saying what
  to set ([Kubernetes](docs/administering/kubernetes.md#plugin-configuration)).
- **A game missing its console's own firmware says so, or opens another way**,
  where the first way was tried and failed.
- **Discover's Request / Find opens the title**, where it can be asked for. It
  went to Home.
- **A big game or film opens over a slow connection**: the web pod kept what the
  browser hadn't taken yet in its memory, ran out and restarted, for everyone.
- **What's found and wanted has its cover**: a title a film, series, comic or
  game manager or Wanted had from a catalogue lost its picture in search, in
  the library until it arrived, and on Wanted's calendar.
- **More covers**: a video asked for by its address has the picture of the
  directory that lists it, a series no catalogue has art of has its release's,
  and a `.bmp` beside a title is its cover too.
- **Kapowarr answers for one volume without reading its whole library**
  (Kapowarr 1.2 or newer).
- **Home's Continue and the shelves are quick with a large library**: a
  media server is asked once for what you started or finished, not for every
  title at each view. A title opens without waiting on each plugin in turn.
- **Audiobookshelf's places that can't be read are said**, where every book
  showed as not started.
- **Two YouTube downloads at once** have the memory they need (768 MiB): one
  could lose its best formats.
- **YouTube's missing formats are back**, with yt-dlp 2026.12.12. When a site
  has changed past the yt-dlp you have, the download says a newer one is
  needed and where to give it
  ([yt-dlp](plugins/yt-dlp-integration/docs/README.md#a-newer-yt-dlp)).
- **A finished download says what it lacks**: one that worked with formats
  missing was only logged. It's in Activity beside the download, and in its
  notification.
- **A download's other files are kept, and named**: a film, comic or game is
  one file of its download, and the rest, a second film among them, was deleted
  with it unsaid. The title's History says which weren't imported, as it does a
  cover or gamelist entry that failed, and the download stays on its client. So
  does a pack with files whose episode TV can't tell.
- **Activity's retention** asks for the titles you've started or finished, not
  every title, unless a rule goes by size alone.
- **A rename template naming a placeholder there isn't** (`{titel}`) files
  nothing, and the Doctor's **Settings known** says which there are
  ([Storage](docs/administering/storage.md)). Files were misnamed. An
  in-game save's file name says the same.
- **Newznab: a category that isn't a number** is said by the Doctor and the
  indexer's Test. It was left out of the search in silence.
- **Navidrome's albums have their covers**, in the library and on Home, and
  **Kavita's** no longer fail to load.
- **Services needs no other plugin**: with tiles of your own, the Doctor no
  longer says one is missing.
- **One user can't fill the server's disk**: their files, documents and tags
  together have a limit (5 GiB), those begun and not finished too, and some of
  the disk is left free for the server
  ([`PALANTARR_DATA_RESERVE_MB`](docs/administering/configuration.md)). They're
  told when either is reached.
- **An archive brought back takes no more memory than it may**, whatever it
  unpacks to or says it lists. Nor does reading what a user has here, however
  much of it there is: it's read a page at a time, and how many places, tags
  and files they have has a limit.
- **A grant's token is in no log**: the web pod's nginx and Compose's auth
  proxy leave it out of the paths they log
  ([Security](docs/administering/security.md)).
- **Android: only an open viewer takes the lock screen**, keeps the phone awake
  or pops out. Any plugin's screen could, and could end the app with a picture
  too large.
- **A mistyped quality or language in a profile is refused**: its allowed
  qualities, cutoff and languages are picked from those known. A term no
  release's name can match, or a score for a custom format there isn't, is
  said by the Doctor and by Test, with what is known; each was left out
  silently.
- **A video that's in the library already is skipped by its scan**, which said
  each time that it failed.
- **A plugin you deploy by itself says it's off**, on **Plugins** and the
  Doctor, and is turned on there. One with only a viewer, a view or a widget
  stayed off with nothing said and no way to turn it on
  ([Plugin token](docs/administering/plugins.md#plugin-token)). A device says
  which of its server's plugins are off there and who can turn them on, and
  isn't handed one that's off.
- **A catalogue's plugin stays within its memory** in a large library: IGDB's,
  TMDB's and MangaDex's kept every title they were ever asked for, and were
  ended for it. On disk they keep 64 MiB each, what was used longest ago going
  first.
- **A search that finds nothing in Comicarr is no longer shown as failed**. The
  Doctor says when Comicarr has no ComicVine key, without which it finds nothing.
- **A picture over 16 MiB is refused, saying so**, where a plugin read it whole
  whatever its size.
- **What can't be loaded says why, with a Retry**, in every screen; an app
  that doesn't start says so, where it stayed on "Loading…".
- **A file its host couldn't give for a moment opens**: a plugin asks the host
  again, up to three times. One that goes on failing is named, with what it
  said, where the app only said HTTP 502.
- **A job cut off by an update says so and runs again** once its plugin is back,
  where a long scan read as failed
  ([Scheduled jobs](docs/administering/plugins.md#scheduled-jobs)).
- **A disc is judged by its video, not by the folders beside it**: a readable
  copy that kept its `AACS` folder plays, where it was refused as encrypted.
  What of a disc is encrypted, damaged or cut short is named in the history when
  it's imported, an image too, and as it plays
  ([VLC integration](plugins/vlc-integration/docs/README.md#encrypted-discs)).
- **What the app says is seen in full screen**: toasts, errors and dialogs
  show over whatever fills the screen, in any viewer, and those with a button
  can be pressed there. The notice of a server that doesn't answer has a
  **Close**.
- **A downloaded disc is brought as it was**, with its own folders beside
  `BDMV` or `VIDEO_TS`. One without its index is named by the scan
  ([Movies](plugins/palantarr-movies/docs/README.md)).
- **A game that fails as its emulator starts gives the emulator's own reason**,
  and one whose emulator breaks as it's made no longer waits for ever. A game
  with no file the emulator opens has **Retry** too.
- **A Saturn game kept as a `.chd`** asks for the console's own firmware before
  it opens: the emulator's stand-in can't start one.
- **A game its emulator doesn't take says so**, with the reason the emulator
  gave and **Retry**, in place of the emulator's own menu.
- **A game of several discs starts**, with the others in the emulator's own
  **Disks** menu. EmulatorJS stopped at any with more than one.
- **A library of tens of thousands of titles no longer stops the server**: it's
  kept in memory once for everyone, up to a limit you can set
  (`PALANTARR_LIBRARY_CACHE_MB`). A large manager's library is read faster.
- **A disc's menu answers at once from a fast disk**: what you chose could show
  up to 20 seconds late.
- **A kept title's files are saved in one zip** with the server out of reach;
  before, a device said it had none.
- **Android's notifications show palantarr's logo**, not a blank square.
- **A session's Options can be reached in full screen**: its buttons go after a
  moment, and come back at the bottom edge or with a touch there. They were
  left behind.
- **A server that doesn't answer is said**: past ten seconds the app shows how
  long it has waited, over any screen, with Reload, and logs which request.
  Before, a screen stayed at "Loading…" with nothing to go on.
- **A disc downloaded as a folder is imported whole**: a `BDMV` or `VIDEO_TS`
  folder went into the library as its largest file only. Its size counts all of
  it, and its art goes beside it, not in it.
- **A followed tag's requests go by the group you're in now**, as the server
  has it: a follow synced from a device could name another group and pass its
  rules and quotas. An open request brought back from a file is held to them
  too, and nobody's digest can be written from outside.
- A title read on two devices apart opens at the place reached last, and
  says so if the other was further on.
- The scenarios' download steps (what's under way, what the source gave) are
  written once.
- Discover follows the age limits: each title carries its plugin's age
  rating, and one a limit hides is left out of the page and its Home widget.
- **Kavita's series have their age ratings**, so an age limit holds for them,
  and one whose metadata can't be read says so.
- **All of Komga's series are listed**, not the first 500 (200 in the
  calendar); a series' books too.
- **A title you hold that no catalogue named shows as held in a search**, as a
  request for it already found it.
- **A viewer that runs in the app fits its window**: the reader's buttons were
  scrolled out of sight under the viewer's own bar.
- **An indexer that isn't set up no longer fails a search**: "Search failed" is
  said, and the search tried again, only for one that is and didn't answer.
- **A title another manager fetches reaches your media server**, one that was
  down when it arrived too: a request that becomes available says so whoever
  filed it, not only palantarr's own managers.
- **A plugin that's back is asked at once**: its failure isn't shown for up to
  half a minute (or five, after a long one) once it runs or answers again.
- **Home saved from a phone keeps its wide layout**: it was stored as the
  phone's one column, for every screen.
- **A signed-out device says so as it opens**, and one out of step with its
  server, not up to 45 seconds later.
- **Activity keeps itself up to date** while a download is unfinished, and a
  download being tried again says why the last try failed until it has some of
  the file.
- **An age limit holds on Jellyfin's and Plex's files**: a title over it
  could be played or downloaded by its direct link.
- **A comic's own age rating counts** (its ComicInfo's), so an age limit
  hides it; one that says none takes its catalogue's.
- **Komga's books open in the Reader** where a series is one book.
- **A book reopens at the same words** on another screen or text size, and
  opening its title no longer saves an earlier place over a later one.
- **An age limit holds on Home and when asking**: a plugin's "Recently added"
  no longer lists titles hidden from you, and a search to request one is held
  to its rating here, or its catalogue's (MangaDex's).
- **A source that's away doesn't cost you its releases**: they're tried again
  later, and another looked for meanwhile, not blocklisted.
- **Downloads of one title that fail together** are each blocklisted.
- **Jellyfin picks up the first title** of a library it had found empty.
- **A series on Jellyfin or Plex plays**: its episodes are listed, not a file it
  doesn't have.
- **An episode's file names its number once.**
- **Sync now finds what's new on your server at once**: new titles and
  replaced files, which a device otherwise looks for every ten minutes.
- **Plugin screens, Launch and Copy work over plain http**, by a server's name
  or address on the home network.
- **A scan run by hand shows what it found** in the library at once.
- **A server that follows another offers Keep offline** in a browser too.
- **A hosted plugin's call no longer fails now and then** with "connection
  reset", when the other side answered early.
- **A question asked from inside a viewer shows over it**, so which copy of a
  save to keep can be chosen.
- **A page with your server away**: a part that needs the server is one line
  with a Retry, not an error over the rest.
- **Settings, This device** no longer asks you to sign in again once you have.
- **A file from a plugin the server hosts** downloads, plays and is kept
  offline: it was refused, and one over 4 MB would have been cut short.
- **The sidebar's foot** is readable: Documentation, Settings, health and
  Get the app each have a named row, and nothing is cut short.
- **Several devices of one user stay signed in** with the bundled Dex: each
  sign-in is a client of its own. An older app can't sign in to this server.
- **The bundled Dex's public clients** sign in by the device flow alone.
- **Arrows** reach sections that open and close, and turn a book's page (a
  controller's too) without moving the focus. Focus stays with signing in,
  and the message that nothing opened the page sits under its button.
- **Device folders isn't offered on Android**, which hides other programs'
  files from the app. Where it's already installed, Settings, This device
  says it can't keep them.
- **The web app starts at once** however large the app files it offers are;
  until they're checked the page says so, with Retry.
- **A long folder path** in setup wraps on a phone.
- **A game's, comic's or episode's file** is never claimed by two titles, and
  two different games are never merged into one.
- **A ROM deleted from RomM's disk** is no longer shown as held.
- **Games' scans** no longer report a failure for every new file.
- **A series or book deleted from Komga's disk** is no longer shown as held.
- **The plugin store** lists everything Comics, Games and Movies ask for.
- **A device keeping a copy** no longer asks for the plugin store.
- **Game Boy Color games** start.
- **A kept title whose viewer needs the server** says so, and which plugin can
  copy its file out for other programs.
- **Try again**, when the app didn't open, starts its server again.
- **Get the app** says what Chrome asks when the server is at http, and why.
- **Home's counts** show every media type on a phone.
- **Android**: each build has the app's version code, so it installs over the
  last one.
- **Where someone got to in a media server is theirs alone**: a plugin's one
  upstream account was read for every user, and its recommended lists, read
  marks and play counts were shown to all. An admin now says whose it is in
  the plugin's settings; until then it's nobody's, and with no login it's
  yours.
- **The server no longer stops answering** when a plugin checks in at the
  moment it's asked which plugins aren't back: the two waited on each other
  until its health check had it restarted, about two and a half minutes on.
- **Where someone got to is saved from the reader and the player**: the
  server refused what they sent, for want of the item it already knew.
- **Scans keep titles of one name apart** (sequels, remakes, comics by
  year, games with the same bytes), leave no stray file after an upgrade on
  Linux, and don't repeat the same refusals in the history. A file a person
  picked for its title stays until another is imported.
- **Android**: a sign-in on the server's own page is kept when the app is
  closed soon after, and the item panel and the viewer clear the status bar.
  Setup asks for the home network where Android has apps ask (17 and later),
  and says so when it's refused. Long titles stay inside their covers.
- **Large controls fill the window in every engine**, framed screens too, and
  the desktop app's links open in the system's browser.
- **An address is never filled in for a list setting's entry**, so a plugin's
  own default can't open a host there.
- **An upgrade no longer destroys the file it replaces**: with a name that
  doesn't say the quality (television's, comics' and games' defaults), the
  old file was overwritten. It goes to the recycle folder first now, or
  nothing is replaced and the title's history says why; another title's file
  is never replaced. A scan of the downloads folder replaces a file only
  with an upgrade by its quality profile.
- **An invite opens its profile after signing in**, not the whole app.
- **Discover's covers show again**: a plugin passing on other plugins'
  titles hands their images out as its own and streams them from the
  plugin that gave them (the SDK's `relay`), so a framed screen shows
  them; the inbox's catalogue search too.
- **A title the library already holds isn't fetched again when
  requested**: a scan keeps the catalogue's ids for a file it finds
  (Games dropped them), asks again on the next few scans when the
  catalogue couldn't name it, and a request whose title the library holds
  under a record without ids (one of that name and year, and for games
  that platform) is answered as owned, the record given the ids. Two such
  records aren't guessed between.
- **HTTP and yt-dlp downloads are imported**: they were saved outside
  the category folder their manager imports from, so none was; each is
  saved in its category's folder under `/media/downloads`.
- **A download that can't be imported lets its title go**: one whose
  files are outside the manager's folders, gone, or nothing it imports
  is blocklisted and the title searched again, rather than left
  downloading.
- **NFO sidecars land beside their file**: a manager's arrivals are named
  from the media root, its library's folder first, not from its own
  library.
- **A fresh install's library folder is made**, so its Doctor is green
  before the first import; a volume not mounted still fails.
- **LibriVox ZIPs download**: an unescaped link was refused and the
  refusal swallowed; it is escaped, and a failed hand-off says why.
- **Screens' writes send their bodies**: Activity's Remove and retention
  rules, the Dashboard editor, Notifications' Test and preferences,
  Custom CSS's Save and Reports sent nothing, or the wrong thing.
- **A Wasm plugin follows redirects**, each hop judged, as a native one
  does: Open Library's covers and the Archive's images came back empty.
- **A widget on a merged view answers when one plugin hangs**: a view a
  plugin asks for has half the deadline, so the hanging plugin is a
  failure beside the answer.
- **A backup brings back the Kubernetes installer's plugins**: their pods
  are the cluster's, outside the database, so a backup restored beside a
  new cluster lost them. Each install's image is kept in the store
  (`pod_plugins`), and at start a plugin whose pod is missing is deployed
  again, with the signature verified when it was installed.
  ([Kubernetes](docs/administering/kubernetes.md))
- **NFO and HTTP download write files as Wasm**: hosted in the server,
  NFO writes sidecars in the `mediaRoot` an admin set and HTTP download
  downloads into the `downloadDir` an admin set (both `directory`
  settings), from hosts an admin opened (`allowedHosts` written as URLs);
  neither dry-runs any more. `sidecar.write`'s answer loses `dry_run`.
  ([Storage](docs/administering/storage.md#in-process-plugins))
- **A history, catalogue or queue that can't be read is an error**, not
  nothing: managers' history, catalogue search and lookup, and download
  queue say why; a catalogue nobody offers is still nothing.
- **An LLM budget isn't overrun by concurrent asks**: its count is
  written over the version read, retried on a conflict.
- **A provider order names real ids**: `PUT /api/v1/providers/{service}`
  refuses a service or plugin that isn't a valid name.
- **TV matches a series by its whole title**, never a substring or its
  ids against another's; a scan reports a download it fails to import,
  and a search for missing episodes fails with the searches that did.
- **Scan jobs fail with what they couldn't do**, said once; files a scan
  couldn't read are counted among its failures.
- **A download watch that can't keep what it saw sends nothing**, and
  says why.
- **Managers' jobs may run an hour**, not the default.
- **An `.nfo` lends its ids only to the title it names**: only its own
  elements count (not an actor's or a collection's), a catalogue it names
  two ids in names neither, and one with no title lends a file whose
  name has no ids none.
- **Home's buttons go somewhere**: unset, the buttons widget links the
  first screens in the user's sidebar, from whichever plugins; its old
  defaults named `reports`, and `#library` and `#calendar`, routes that no
  longer exist.
- **The demo agrees with itself**: its plugins are their manifests, Demo
  games among them (its screens, Home widget and guides); its media types
  and contributions are what the server makes of them; its counts and
  plugin names come from its library and plugins. The server's
  `demo_fixtures` test and the demo scripts' checks hold each to its source.
- **The sealing key can be restored**: the docs saved Kubernetes' Secret
  as YAML (uid and resourceVersion with it) and gave no restore, and on
  Compose a fresh volume made a new key. They save the value, and restore
  it: a Secret made before installing (`server.secretKey.existingSecret`),
  or `PALANTARR_SECRET_KEY` in `.env`.
  ([Kubernetes](docs/administering/kubernetes.md#storage-and-upgrades))
- **CI checks what ships**: a release's Compose bundle (images pinned by
  digest) is what the Compose check starts, and the release publishes
  only that bundle (by its hash); its packaged charts are checked as
  pushed (every image pinned, pods and signature policy); the Compose
  check signs in through the login overlay's Dex; and publishing the
  charts needs the Compose check.
- **A release installs its own plugins**: the registry index named
  `:main` images and Wasm, and a release read main's index. A tag build
  now builds the images carrying the index (the server's, the store's)
  after the rest, with the index pinned to the release's artifacts by
  digest (`pin-digests.mjs --index`), and a release's server and store
  read that copy first. ([Managing plugins](docs/administering/plugins.md#registries))
- **A backup brings back in-process plugins**: their modules are files in
  `/data/plugins`, outside the database, so a backup restored onto a fresh
  volume lost them. Each install's source and hash are kept in the store
  (`hosted_plugins`), and at start a missing module is fetched from its
  source again and refused if its hash differs.
  ([Docker Compose](docs/administering/docker.md#storage-and-upgrades))
- **`restore -` needs the backup's size free once**: it read standard
  input into a scratch file, then copied that to the staged one. It
  streams into the staged file now; the admin docs say the space each
  command needs.
  ([Docker Compose](docs/administering/docker.md#storage-and-upgrades))
- **Compose's project is `palantarr`** wherever its files are unpacked, so
  a new release's `check` beside the old opens the same volumes; and each
  container is given 15 s to stop, past the 10 s drain.
  ([Docker Compose](docs/administering/docker.md#storage-and-upgrades))
- **The CLI's `app` offers what's routed**: `--method` takes GET or POST,
  the methods the server routes to a plugin's endpoint; PUT and DELETE
  are gone. The CLI guide names the requests plugin by its id,
  `palantarr-requests`. ([CLI](docs/operating/cli.md))
- **Probing reads through a buffer, off the runtime**: `palantarr-probe`
  read a file unbuffered, so one `lofty` took for an MP3 was read a byte
  a call (14 s for 11 MB); and the managers probed, hashed and read
  archives and DAT files on the plugin's async runtime. Reads are
  buffered, and that file work runs on blocking threads.
- **A hosted plugin's output reaches the server's log**: the Wasm plugin
  host dropped what a plugin wrote to stdout and stderr, so an event
  handler's error, logged after the event is acknowledged, went nowhere.
  Each line is now a server log event with the plugin's id (stderr at
  `warn`, stdout at `info`), cut at 4 KiB.
  ([Managing plugins](docs/administering/plugins.md#in-process-and-standalone-plugins))
- **A comic archive isn't probed as audio**: `palantarr-probe` handed a
  zip or RAR to `lofty`, which took a page starting like an MPEG frame
  for an MP3 and searched the whole file for its next frame, a byte a
  read: about 14 s for a 6 MB `.cbr`, on the plugin's async runtime,
  each time a manager identified one. An archive is now no media file to
  `probe` (`archive` reads it).
- **A server without a data directory keeps its tables**: its database
  is in memory, and went with the one connection that held it, so a
  request cancelled mid-query (its client timing out) left every later
  one failing with `no such table`. The store now holds a connection of
  its own beside the pool's for as long as it lasts.
- **An event is acknowledged, then handled**: the SDK answered
  `POST /v1/events` only when the plugin's handler returned, so a handler
  slower than the server's 15 s delivery timeout (a manager searching
  again on `download.failed`) was cut off and sent the event again. It
  now answers `202` once the event is read and handles it after, 32 at a
  time per plugin (`503` past that, which the server delivers again); a
  hosted WebAssembly plugin does the same, the host keeping its call
  running to its deadline after it answers. A handler's error is logged,
  no longer retried. ([The contract](docs/developing/plugins/contract.md#besides-answering))
- **A failed download is replaced once, not twice**: a manager handling
  `download.failed` blocklists and searches again, which can outlast the
  server's 15 s delivery timeout; the server then delivered the event
  again, and the second handling grabbed the same replacement release
  beside the first (or, arriving after it, blocklisted the replacement).
  A blocklist entry now keeps the downloads whose failing it records
  (client and id), and a failure heard again (or a stall then a failure of
  one download) is handled once. A release being fetched for a title is
  never handed off again, however stale the copy of the title asking.
- **A file already being downloaded isn't downloaded again beside it**:
  Palantarr HTTP download refuses a second `download.submit` to a file
  name queued, running or paused, rather than fetching it all to find
  the file taken.
- **HTTP downloads show their progress**: Palantarr HTTP download kept a
  running download at 0 bytes until it finished; it now records the bytes
  written and the length the upstream said each second, so the queue
  shows progress and what's left.
- **A plugin whose registration answer is lost is reachable again in a
  second**: the server issued a key the plugin never got, called it with
  that key (refused), and refused its registrations without it until it
  expired 90 seconds later. A registration without the key now asks the
  plugin whether it holds it (`GET /v1/key`), and is issued another if
  not; a plugin called with a key it doesn't hold registers again, one
  registration at a time. ([Registering](docs/developing/plugins/overview.md#registering))
- **Jellyfin's "Recommended" is Jellyfin's**: it was the plugin's own
  query (unplayed, by rating); it is Jellyfin's film recommendations
  (`/Movies/Recommendations`). Jellyfin recommends no series, so series
  have no recommended list.
  ([Jellyfin](plugins/jellyfin-integration/docs/README.md#brokered-capabilities))
- **Plex's "Recommended" is Plex's**: it was the plugin's own ranking of
  unwatched titles by rating; it is each library's Recommended hubs
  (`/hubs/sections/{id}`), in Plex's order.
  ([Plex](plugins/plex-integration/docs/README.md#brokered-capabilities))
- **Audiobookshelf searches with its own search**: it read every library
  whole and filtered it; it now asks each library's search endpoint, with
  the books of the series and authors it matches.
  ([Audiobookshelf](plugins/audiobookshelf-integration/docs/README.md#search))
- **The Internet Archive's indexer offers what it says it does**: it
  matched only Creative Commons licence URLs; public-domain items the
  Archive records otherwise (`rights` "Public domain…", a scan
  `NOT_IN_COPYRIGHT`) are offered too.
  ([Internet Archive](plugins/archive-org-integration/docs/README.md#as-an-indexer))
- **Project Gutenberg asks Gutenberg**: search and lookup read its own
  catalogue through its OPDS feeds, not the Internet Archive's mirror; a
  book's id is its ebook number. Its answers are recorded
  (`tools/record-upstream.sh gutenberg`).
  ([Project Gutenberg](plugins/gutenberg-integration/docs/README.md))
- **LibriVox offers no "popular" list**: it was the recent list from
  offset 25, and LibriVox ranks nothing; `recent` stays.
  ([LibriVox](plugins/librivox-integration/docs/README.md#capabilities))
- **A downloaded film or game is named by its title, not its release**:
  a finished download for nothing tracked was filed under the client's
  name for it (`Some.Film.2001.1080p.BluRay.x264-GRP`); Movies and Games
  now parse it (`Some Film (2001)`).
  ([Movies](plugins/palantarr-movies/docs/README.md#brokered-integrations))
- **A merged item no longer shows through its least restricted copy**
  (security): the library, its page and its counts keep a title merged
  from several plugins only if the policies allow every plugin's copy,
  and search and the calendar show any copy of it only then, so one
  plugin leaving it unrated doesn't show it past another's rating. ([Policies](docs/developing/plugins/plugin-api-and-policies.md#policies))
- **Movies, TV and Games import as Wasm**: hosted in the server, they
  scan, import finished downloads and recycle in the folders an admin set
  in their settings (a new `directory` setting kind, given to the plugin;
  never its defaults). The server mounts the media volume in-process
  (`compose.media.yaml`, the chart's `plugins.media`).
  ([Storage](docs/administering/storage.md#in-process-plugins))
- **A request the catalogue couldn't answer says why**: Movies, TV and
  Games record in the title's history why its catalogue lookup failed (a
  refused grant, a catalogue down), where before it was titled by its id
  with nothing said.
- **A film requested and scanned is kept once**: a request by the
  catalogue's id (`949`) now finds the film a scan keyed `tmdb-949`, and
  keeps the asked id so its status is found by it.
- **A series requested and scanned is kept once**: a request by the
  catalogue's id (`1396`) now finds the series a scan keyed by its TVDB
  id, and its status, problem reports and removal are found by the asked
  id. Games finds an owned game the same way.
- **A plugin's rollout no longer leaves it unreachable**: a new pod has
  no key, so it waited for the old one to go quiet, and the Service sent
  the server to a pod that refused it. A stopping plugin now says so
  (`POST /api/v1/plugins/stopped`, with its key), and plugin Deployments
  stop one pod before starting the next. ([Registering](docs/developing/plugins/overview.md#registering))
- **A defaulted HTTP client keeps the guard**: the SDK client's
  `Default` (a plugin's derived `Default` makes one) is the guarded
  client, refusing link-local and metadata addresses, redirects included.
- **A manifest names hosts, not addresses**: a hosted plugin's
  `allowed_hosts` entry that is an address, however spelled, is dropped;
  a name's resolution is vetted.
- **The chart's login trusts only verified emails**, with the bundled
  Dex too, as Compose's does.
- **A stored secret doesn't follow a changed port**: changing any other
  setting, a number included, without the secret again clears it.
- **Merged views name a plugin that doesn't answer, not its address**,
  as its own pages already did.
- **One line for what didn't answer**: a merged view says "N sources
  didn't answer" by name (the host API's `unanswered`), linking the
  Doctor for admins; only its own media types' sources, and a plugin
  not set up isn't one (the Doctor says what to set).
- **One byte size in the app and plugin screens** (`palantarr.bytes`),
  in the server's binary units.
- **A reported film or series never gets the same release again**: a
  title remembers the release its file came from, and a problem report
  blocklists it before searching.
- **A frontend reaches only what its screens read**: its `capabilities`
  list, which granted merged views and downloads beside them, is gone
  (its search box still searches).
- **Movies' wanted search needs someone who manages plugins**, as its
  other app routes do.
- **An uninstall that can't forget the plugin says so**: the Kubernetes
  installer reports a store failure instead of leaving the plugin's
  approvals and secrets behind in silence.
- **Security lows**: a plugin asking its own request status needs that
  need approved; registration says nothing of why a URL didn't answer,
  and the chart allows its namespace only; a plugin without a server
  answers this machine only; errors name a plugin, not its address, nor
  a registry's credentials; store icons come only from beside the index,
  and its reads are capped, as signature reads are; a doc's needs hold
  however its path is spelled; a kept secret goes when its entry points
  elsewhere; a log field can't write a line. Another site can't write
  from another port, nor call a plugin's app at all. The installer's
  pods add no capability or host port, run non-root under seccomp and
  read only the plugin token; the signature policy checks ephemeral
  containers and admits the chart's own pinned images; only the ingress
  controller's pods reach the web app. The Rust base is pinned by
  digest. Keys compare in constant time, a 32-character key is hashed, a
  key file others can read is refused; an admin's URL without a port
  opens one; hosted plugins have no sockets; the app's policy loads
  nothing by default but its own.
- **Managers hear a download fail**: Movies, TV and Games subscribe to
  `download.failed` and `download.stalled`, blocklist the release and
  search again; Movies alone claimed to and never heard them. A download
  that finishes as a folder is imported by Movies and Games too, not
  left for the next scan.
- **Wanted lets go**: a wish whose download fails is wanted again; a
  wish can be removed; a subscription taken out of the settings stops
  grabbing.
- **Nothing goes unheard or unsaid**: a reported problem reaches the
  admins' channels; an RSS sync says which indexers failed beside what it
  took; SABnzbd's stalled download is the typed `Download` payload; a
  release's protocol keeps its own name as its tag; `download.remove`
  has its payload, `DownloadRemoveRequest`.
- **A failure reads as one**: Prowlarr no longer says "All healthy"
  when it can't read indexer status; a downloader's submit fails when its
  job isn't recorded; a manager's scan lists downloads it couldn't
  import; the assistant never resets a day's token count it couldn't
  read; notifications says when preferences or a digest couldn't be read
  or kept, and when a sent digest would send again. Dashboard says when the
  server couldn't gather its tiles; Requests says what didn't load; an
  uninstall says what it left behind; the demo says what needs a server.
- **Requests' Home links open it**: they named its old id.
- **Conformance checks what's brokered**: `palantarr-conformance` holds
  the read-only brokered services (queue, history, indexer and catalogue
  searches, discover, progress, tiles) to their payloads' shapes, and the
  stack tests run it, with keys, against palantarr's own plugins.
- **An installed plugin's id is its pod's from the start**: another pod
  holding the plugin token could register the id first and take the
  trust its signature earned.
- **No one signs in by sending a header**: behind the chart's nginx
  Ingress without its login, a client's own `X-Auth-Request-Email` reached
  the server; it is cleared unless a login sets it.
- **A plugin inside palantarr can't hold the server up**: a call ends
  after 60 seconds whatever it waits on, a plugin runs 16 calls at once,
  its answers and the instances it makes are capped, and its own requests
  connect within 10 seconds.
- **A plugin acting for an admin reads only what it was approved for**:
  a dataset gated on an admin's permission was read by any plugin holding
  an admin's grant. Reports asks to act with `manage_plugins` to show an admin
  theirs.
- **A framed plugin screen stays in its frame**: it could send its frame
  to another site with what it had read; the app now frames only its own
  pages, and answers only the screen it started.
- **Only palantarr's main and release builds sign as palantarr**: its
  signer was any build of its CI, a branch's or pull request's included;
  a pull request now builds without the right to push or sign.
- **Forgetting a plugin forgets everything kept for it**: its approvals,
  settings, secrets, data and trust went with it only in part, so the next
  plugin to register its id could inherit them.
- **Plugins inside palantarr reach only what an admin allowed**: a
  hosted plugin's own setting defaults no longer open hosts to it, it no
  longer reads the server's environment (where palantarr's secrets are),
  and an address is judged however it's spelled (`127.1`, `2130706433`).
- **Plugins answer only the server, and reach only what they may**: a
  plugin inside palantarr answers a call only with the key it was issued,
  as a separate one does; no plugin's requests go by a proxy from the
  environment (which resolved names past the guard); and "this network"
  (0/8) and local NAT64 are refused, benchmarking and reserved networks
  never public.
- **The app opens a server's page**: inside the desktop or phone app, a
  server's own page offered to connect to a server again instead of
  showing it.
- **IGDB answers what it's asked**: the plugin sent its queries where IGDB
  doesn't read them, so every search, lookup and list got the same game. Popular
  games are the most rated, not a few rated 100, and a game out on several
  platforms one day is in the calendar once.
- **Audiobookshelf libraries over 500 items are read whole**, a page
  at a time.
- **Kavita downloads stream**: a series' archive is passed on as it
  comes, not held in memory first.
- **Movies finds .mpg, .mpeg, .flv and .ogm films**, as TV does.
- **An imported 1080p profile is the 1080p one here**, not a 4K profile
  listed before it, in TV as in movies.
- **Games' storage check names a missing library folder**, as movies'
  and TV's do.
- **A blank setting is unset**: a URL or text setting left as spaces
  takes its default, or says it isn't set, in every plugin.
- **Managers see their downloads.** Movies, TV and games declare the
  queue they read, so the broker no longer refuses it.
- **No call goes round in a circle.** A brokered call skips every plugin
  already answering further up it.
- **Tighter security, from a review.** A stored API key is cleared when
  its plugin's URL changes without it; the server follows no redirect from
  a plugin and refuses every cloud metadata address, however written; a
  plugin screen that tries to leave palantarr is closed; only a plugin
  admin sees where plugins run; images stay out of shared caches; the
  plugin installer's account is held to plugin pods by an admission
  policy; the signature policy refuses images no trusted signer covers
  (`admissionPolicy.trusted` replaces `imagePattern`).
- **Movies reads more real release names.** A year in a group with other
  words (`Nosferatu (1922; restored)`), a year joined by a hyphen
  (`Nosferatu-1922.mkv`) and a quoted title parse.
- **An approved removal removes the title it names.** Movies, TV and
  games read the removal request's own id as the title's.
- **Plugins come back promptly after the server restarts.** A failed
  registration is retried from a second, doubling up to the 30s heartbeat.
- **`backup -` refuses a terminal**, and the Compose docs pass `-T`: through
  a pseudo-terminal the database came out with CRLF line endings.
- **`backup -`, `restore -` and `check` work on the chart.** They wrote
  scratch files to `/tmp`, which the server's read-only root doesn't have;
  they now use the data directory.
- **The logo blinks.** The logo animation setting moved a CSS pulse; the
  eye now blinks: every 5s (`always`), on hover or on click.
- **Replacing a file on Windows waits out a scanner.** A replace denied
  while something briefly held the target open is retried for about two
  seconds.
- **Restarts no longer wait 30 seconds for an open browser.** Stopping, the
  server ends live-update streams and drains other requests for at most 10s;
  plugins drain theirs the same way.
- **A scheduled job running at shutdown finishes.** The stopping server
  starts no more and waits for those running, within the same 10s.
- **The Doctor's sealing-key warning** read with a run of spaces mid-sentence.
- **Requesting a film Radarr already has says so.** It was sent to Radarr
  again, which refused it; a film Radarr has also shows as in its library
  when looked up.
- **Chaptarr's books are on the calendar.** Chaptarr's calendar picks
  books by their work's first release, so most were left out; the plugin
  now reads its library and dates each by its edition (setting
  `calendarFromLibrary`, on by default).
- **Requests reach Chaptarr.** Chaptarr refused every book request
  (HTTP 400) over one field in the plugin's request.
- **A server's page in the desktop app can't reach the app's internals.**
  The window exposed Tauri's API to every page it opened; it doesn't, and
  its title follows the page by itself.
- **A plugin's framed screen looks like the app.** It had the theme's
  colours but the browser's own buttons, inputs and selects; the reports
  screen showed it most, with a stray "null" besides.
- **A film downloads through Jellyfin, Plex, Komga or Audiobookshelf
  whatever its size.** Each read the whole file into memory and gave up
  after 60 seconds; they pass it on as it comes, stopping only if it
  stalls.
- **A setting that's wrong stops the start, not quietly changes it.** A
  mistyped `PALANTARR_VERIFY_SIGNATURES` meant `auto` and a bad `PORT`
  meant 8080; the desktop app kept its data in a temporary folder when it
  found no home folder. Each now refuses, saying what to set.
- **A failed HTTP-directory request says it failed.** When the downloader
  or the broker failed, the request came back "available" with a link.
  It comes back failed, with why; only with no downloader at all is the
  link the answer.
- **A slow service says so.** Some integrations waited 20 or 30 seconds
  for their service, longer than the server waits for them, so a slow one
  showed as the plugin timing out. Every integration gives up on its
  service after 12 seconds and says which service was slow.
- **Age ratings read the same everywhere.** Plex didn't know `E` or
  `TV-Y7-FV`, and Jellyfin didn't know `TV-Y7-FV`, so an age limit let
  those through from them. One reading serves every plugin.
- **A plugin can't make the server hold too much.** The server read plugin
  answers, WebAssembly modules and signature documents whole, however
  large. Each is read under a limit: 64 MiB for an answer, 16 MiB for a
  UI file, 128 MiB for a module, 4 MiB for a manifest or signature.
- **The server's artwork references stop growing.** Its cache of which
  source has which item's art kept every answer for good; it keeps at most
  50,000, dropping expired ones first.
- **Artwork from several sources comes as fast as the slowest one.** The
  library and calendar asked artwork sources one after another; they're
  asked at once now, and the first in your order still wins.
- **Downloads of any size.** A bundle over 4 GiB came out corrupt, a file
  that couldn't be fetched was left out of it unsaid, and any download
  was cut at five minutes. Bundles use Zip64 when they need it, name what
  couldn't be fetched in `MISSING.txt`, and a download runs as long as its
  bytes keep coming.
- **A newer plugin registers.** A doc section, image size or fill kind this
  server doesn't know failed the plugin's registration or answer. A doc
  goes in the default section, a size is the default size, and an unknown
  fill shows nothing.
- **A public frontend opens at its own address.** At `/p/<slug>` (and a
  locked one at `/f/<slug>`) the app's styles and scripts didn't load.
- **Requesting from an HTTP directory doesn't crawl it again.** A crawl
  answers browsing, searching and requesting for five minutes.
- ***arr history finds older events.** Filtered by event (only imports,
  say), Radarr, Sonarr, Lidarr, Readarr and Chaptarr looked through their
  newest 200 entries and no further. They read on until they have enough.
- **A long *arr queue shows whole.** Radarr, Sonarr, Lidarr, Readarr and
  Chaptarr read only their queue's first 100 entries. They read it to the
  end now.
- **yt-dlp downloads queue, survive restarts, and say where they went.**
  Over `maxConcurrent` a download was refused, a queued or paused one
  never ran, and a restart left jobs "downloading" for good (and so refused
  everything after). Downloads now queue and run in the background, pick up
  after a restart, and their completion carries the file's path.
- **HTTP downloads of any size, queued for real.** A download was held in
  memory whole, ran inside the request that asked for it (cut off after a
  minute), and one queued or interrupted by a restart never ran. Downloads
  now stream to disk in the background, up to `maxConcurrent` at once,
  and pick up again after a restart.
- **The yt-dlp plugin's image has yt-dlp.** It shipped without it, so it
  couldn't download anything. It now carries yt-dlp's standalone build, a
  pinned release held to its published checksum, which runs on the pod's
  read-only filesystem.
- **HTTP directories in any script, and one down doesn't hide the rest.**
  A listing with multi-byte text in a row could crash the plugin, and one
  unreachable source failed the whole library and search. Rows are cut at
  character boundaries, and a failing source is skipped and logged.
- **Files are never replaced by mistake.** On Linux, a "file exists" error
  was taken for a move across disks, and copied then deleted; a move or
  write told not to overwrite could still replace a file that appeared a
  moment before; and a download replaced a file already there under its
  name. Moves now can't replace a file unless told to, renames are made
  durable, a download never replaces a file, and large copies no longer
  hold up the plugin while they run.
- **One server replica, said so.** The chart and docs say the server runs
  one replica on purpose (SQLite, and plugin state in memory), it's
  replaced with `Recreate`, and scheduled jobs no longer claim to be safe
  across replicas.
- **Hardening.** The web pod sends security headers; every pod in the charts
  runs under the default seccomp profile, without a service-account token it
  doesn't use; a framed screen can't carry data out through image URLs; only
  plugins trusted in-app may theme the app; live events tell browsers what
  changed, not the data; and registration and plugins' upstream calls refuse
  link-local addresses, however written, resolved or redirected to.
- **Secrets stay out of errors and logs.** An upstream call's error carried
  its full URL, keys in the query included; an edited list entry kept its
  secret even when pointed at another URL, and a test then sent it there;
  and settings, the plugin token, grants and the command line's login
  printed in full. Errors now drop the query, a kept secret stays with its
  URL, and printing shows only that a secret is set.
- **Signature checks without loopholes.** `strict` let `:dev` and localhost
  images through unverified; a check that failed still installed when its
  registry was waived; and what was installed was fetched separately from
  what was verified. `strict` now refuses what it can't verify, a failed
  check never installs, and installs are fetched by their verified digest.
  Hosted plugins no longer reach loopback through `*` or a manifest rule.
- **Turning login on no longer publishes known secrets.** `compose.auth.yaml`
  fell back to a cookie secret and client secret everyone could read, and
  listened on every interface. It now needs secrets of your own in `.env`,
  and listens on `127.0.0.1` unless `PALANTARR_BIND` says otherwise.
- **An import sends its stored key only to its own server.** Movies' and
  TV's import took a URL from the request but the stored key from settings,
  so the key could be sent anywhere; and with no caller, the admin check let
  it through. The stored key now goes only to the stored URL, and imports
  (and TV's other admin work) need someone who manages plugins.
- **A plugin can't act as an admin unless approved.** Called for an admin,
  any plugin could install and forget plugins or list users through the
  plugin API; and a plugin asking for itself was handed to others as a
  made-up admin. Acting for a user, a plugin now has their everyday
  permissions; an admin's only when it declares them (`acts_with`) and an
  admin approves. Asking for itself, it's no user.
- **A plugin's screen stays in its frame.** A framed screen could reach the
  rest of the API as you with `..` in a path to its own backend; the Home
  html widget let `java&#9;script:` links through; and a plugin's SVG,
  opened on its own, ran its script on the app's origin. Paths refuse dot
  segments, the widget keeps an allowlist, and plugin files are served
  under a no-script policy.
- **Without login, no site can act as you.** The server let any site call
  it across origins, and still believed the user headers it was sent, so a
  page you opened could act as any user, an admin included. Without login
  the headers are ignored and only the desktop and mobile apps may call
  across origins.
- **A live plugin's key stays its own.** Registering again at a plugin's own
  URL returned its key to anyone holding the shared plugin token, and with
  it the plugin's secrets and storage. A live plugin's id now registers
  again only with its key, which the SDK sends.
- **`up` and `verify` close their port-forwards.** On Git Bash each check's
  forward outlived it, with the shell waiting on it: every deploy left
  more running. They close when their check ends or the script exits.
- **The tests pass from any checkout.** A Windows checkout gave plugins'
  screens CRLF line endings, failing the calendar's test; a workspace test
  run turned the plugin host on and its tests loaded wasm components nobody
  had built (or stale ones); and the Kubernetes end-to-end test asked a
  fresh Prometheus for rates before it had any. Plugins' `ui/` files are
  LF everywhere, the host tests build the components they load, and the
  end-to-end test waits for the answer it checks.
- **A library page copies only its page.** Each page, count and merged
  view copied every plugin's whole cached library before filtering it. They
  now read the cached copy in place, and copy only the items they return.
- **Each user's library is their own.** The server cached a plugin's
  library and request statuses for whoever asked first, and served them to
  everyone for the next 30 seconds. A plugin that answers each user
  differently now has each user's answer cached apart.
- **A failed search says so.** When an indexer search or the hand-off to a
  download client failed, Movies, TV and Games took it for nothing found.
  Now the failure, and which indexer or client, is in the item's history,
  under Activity's *Failed*.
- **Releases and downloads have one shape.** Movies, TV and Games guessed
  at indexers' answers (`results` or `items`, `magnet` or `url`), so a
  torrent found only by magnet was dropped, and the release name never
  reached the download client. The SDK now types `indexer.search` and
  `download.submit`, and every indexer, download client and media plugin
  uses those types.
- **Compose is closed by default.** Without login everyone is admin, yet
  the UI listened on every interface and container plugins shared a token
  anyone could read in the repo. The UI (and Grafana and OTLP) now listen on
  `127.0.0.1` unless `PALANTARR_BIND` says otherwise, and the server makes
  the plugin token on first boot, shared with its plugins read-only.
- **Grabs take only the wanted title.** Movies scored releases on quality
  alone, so a search for one film could grab its sequel; TV took any series
  whose name contained the wanted one; Games took the first result. A
  release now has to be the wanted title, and not another year's, before
  it's scored.
- **Plugin signatures are proven.** A signature counted when its certificate
  named the expected signer, even a certificate nobody trusted issued. It
  now has to chain to Sigstore's Fulcio, with its transparency log entry
  proven and its time within the certificate's, before a plugin installs
  or runs in the app.
- **The demo's library sorts and filters as a server does.** Accented
  titles, ties, trimmed search and filter text, merged items' plugins, and
  page limits now match; both are held to one set of cases.
- **Login behind another port.** `ingress.publicUrl` sets the address the
  login's redirects are built from, so a deployment on another port (or
  under a path) completes its login; the local stack sets it from
  `PALANTARR_HTTP_PORT`.

## Earlier

- Login via oauth2-proxy (any OIDC provider, or a bundled Dex).
- The local stack on minikube and compose, the demo plugin.
- The core server, plugin contract, Radarr plugin.
