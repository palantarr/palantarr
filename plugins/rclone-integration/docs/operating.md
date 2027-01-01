# Storage of your own

Everything of your account here, saves above all, can be copied by itself to
storage that's yours. You keep it if this server goes away.

Link it in **Your settings**, under **Copies in your own storage**. When you
press **Link**, a small file is put there, read back and removed, so you know it
works.

| Kind | What you need |
| --- | --- |
| WebDAV | Its address, your user and an app password |
| SFTP | The host, your user, and a password or a private key |
| S3 | A bucket that's there already, and an access key that can write in it |
| SMB | The host, the share, your user and password |
| Dropbox | A token |
| Google Drive | A client ID of your own, and a token |
| OneDrive, pCloud, Box and others | The remote, set up with rclone on a computer |

A host on this server's own network can be linked once your administrator
allows it.

## Getting a token

1. On a computer with a browser, get [rclone](https://rclone.org/downloads/).
2. Run the command shown under **Token**, and sign in where it takes you.
3. Paste what it prints, from `{` to `}`.

For Google Drive, first
[make a client ID](https://rclone.org/drive/#making-your-own-client-id). palantarr
sees only the files it put in your Drive.

## OneDrive and the others

1. On that computer, run `rclone config` and add your storage.
2. Run `rclone config show` and the name you gave it.
3. Paste all it prints.

## SFTP: the host's key

The key the host shows when you link it is kept, and any other is refused from
then on. If the host was set up anew, clear **The host's key** and give the
sign-in again.

## Encrypting the copies

Off unless you choose it: the copies are ordinary files you can open anywhere,
and so can anyone else who can open that storage.

With a password under **Encrypt with a password**, their contents and names
can't be read without it. Keep it somewhere else too: **if it's lost, the copies
are lost.** To read them without palantarr, add a `crypt` remote in rclone, over
the folder they're in, with that password and the other choices as they are.

To stop encrypting, unlink the storage and link it again without a password.
Copies made with another password aren't listed.
