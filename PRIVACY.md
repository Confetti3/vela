# Privacy

Vela has no server, no account of its own, no ads and no tracking. Nothing about you is sent to the people who make it.

## What stays on your computer

Everything Vela saves is in one folder, `%LOCALAPPDATA%\Vela` on Windows, `~/Library/Application Support/Vela` on a Mac and `~/.local/share/Vela` on Linux: your settings, likes, playlists, listening history, lyrics, covers and sign-ins. On Windows sign-ins are encrypted for your account. On a Mac and on Linux they are in a file only you can read, which is not encrypted. Delete that folder and all of it is gone. Only songs you download are elsewhere, in `Music\Vela` or a folder you choose, and lists you export.

## What goes online, and when

- **Lyrics**, if you turn them on: the song's title, artist, album and length go to [LRCLIB](https://lrclib.net).
- **Covers and new music**, unless you turn them off in Settings: when an album on screen has no cover, its name and artist go to [MusicBrainz](https://musicbrainz.org). Discover, the artist and album pages, and the search under All music send names of artists and albums there too, or what you typed. The Discover page asks about the 40 artists you play most. Covers come from the [Cover Art Archive](https://coverartarchive.org), which is kept at the Internet Archive, and similar artists from [ListenBrainz](https://listenbrainz.org). When MusicBrainz is too busy, ListenBrainz is asked for albums too, by artist and the title of a song or two you have. It is also asked which album a song you downloaded is from. They get no name, no account and no play counts.
- **YouTube**, if you sign in or play something from it: Vela uses YouTube API Services to read your playlists and liked videos. It can only read, not change anything. You sign in on Google's own page, so Vela never sees your password. Names and pictures from there are read again within 30 days or forgotten. To find and play songs, the free program yt-dlp asks YouTube for them by title and artist, without your account. YouTube's [Terms of Service](https://www.youtube.com/t/terms) and Google's [Privacy Policy](https://policies.google.com/privacy) apply.
- **MilkDrop presets**, if you download them: they come from GitHub.
- **New versions**, unless you turn that off in Settings: once a day Vela asks GitHub which version is the newest. Nothing about you or your music is sent.

These services see your internet address, like any website does.

## Signing out

Sign out on the Import page and Vela deletes the sign-in and tells Google to end the permission. You can end it yourself at any time in your [Google account](https://myaccount.google.com/permissions). Playlists you imported stay until you delete them, but song names that came from your account are forgotten within 30 days.
