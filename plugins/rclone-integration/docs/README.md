# rclone

Lets each user keep copies of their own data in storage of theirs, which
[rclone](https://rclone.org) reaches: WebDAV, SFTP, S3 and what speaks as it
does, SMB, Dropbox, Google Drive, and OneDrive, pCloud, Box and others by a
remote pasted from rclone. Each user links theirs in **Your settings**
([how](operating.md)); there's nothing to set here for them.

## Setting it up

1. Turn the plugin on and approve **rclone** under Plugins: the server fetches
   its release (about 30 MB) from `downloads.rclone.org` and checks it against
   the digest pinned here. It's in no image. Revoked, no storage is opened.
2. The server needs `PALANTARR_SECRET_KEY`: what users link is sealed under it.
3. For storage on your own network, name its host in `localHosts`.

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `localHosts` | `PALANTARR_RCLONE_INTEGRATION_LOCAL_HOSTS` |  | Which hosts of your own network users may link, by the name or address they type, separated by commas. Any other storage is reached on the public internet only. |

Runs as a container only, `linux/amd64` or `linux/arm64`. Its `/tmp` is where
rclone is unpacked: it needs to be writable and allow programs to run.

## What it may reach

Users choose the address, so each connection is checked where it's made, a
redirect's too: the public internet, and the hosts in `localHosts`, never this
machine. rclone goes through a proxy of the plugin's that does that; SMB, which
takes no proxy, is given the address that was checked.

A pasted remote may only be of the services listed when linking, with only the
options that say whose account it is: none that reads a file, runs a program or
goes elsewhere.

## What happens to a sign-in

It's sealed by the server and sent here only while a copy is made, tried or read. rclone
holds it in memory, under a name made for that once, and is told to forget it
when the server is done, or after half an hour unused. It's written to no file and no
log, and taken out of any error. An admin doesn't see it either, though whoever
holds both the server's key and its database could open it.

A token a service renews is given back to the server, which seals the new one.

## Google Drive

Google is ending the client ID that rclone shares among its users, so each user
gives one of their own.
