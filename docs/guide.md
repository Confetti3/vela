# Guide

## Shortcuts

Press `?` in the app for this list.

| Shortcut | Action |
| --- | --- |
| `Space` | Play or pause |
| `N` / `P` | Next or previous song |
| `←` / `→` | Back or forward 5 seconds |
| `Ctrl+↑` / `Ctrl+↓`, `M` | Volume, mute |
| `S`, `R`, `L` | Shuffle, repeat, like |
| `Ctrl+K` | Find anything |
| `/` or `Ctrl+F` | Search |
| `Ctrl+1` to `Ctrl+8` | Home, Liked, Songs, Artists, Albums, Playlists, Sky, Logbook |
| `Ctrl+,` | Settings |
| `J` | The list that is playing, at the song that plays |
| `Alt+←` / `Alt+→` | Back or forward a page |
| `Q`, `K` | Queue, lyrics |
| `F`, `V` | Stage, next visual |
| `Ctrl+M`, `Ctrl+B` | Mini player, collapse the library or bring it back |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom |
| `Enter`, `Delete`, `Ctrl+N` | Play the selection, remove it from the playlist, new playlist |

## Everything it does

- Seasons, with snow, leaves and petals that pile up on the player. A crew you unlock by listening. Both can be turned off in Settings.
- Covers that are missing are looked up in the [Cover Art Archive](https://coverartarchive.org).
- Cover art in every row, sortable columns, a filter on every list, and selection with Shift, Ctrl and `Ctrl+A`.
- An index of your playlists, albums and artists beside every page, with sorting, pins, and a list or a wall of covers.
- Folders, as they are on disk. A folder plays everything inside it. "Make playlists" turns each folder in it into a playlist, and you can drag a folder, album or artist onto a playlist, or drop a folder of your library on the window.
- Hide what you do not use: buttons, library tabs, parts of Home and columns. Right-click anywhere and open View to turn them on and off. With all four library tabs off the library is gone, and `Ctrl+B` brings it back.
- Songs you can hide. A hidden song leaves every list, search, shuffle and Drift, and keeps its place in your playlists. "Hidden songs" in Settings brings it back.
- Files Vela cannot read are left out and passed over, so they never stop the music. They are listed with the hidden songs.
- Playlists you can create, rename, reorder by dragging, and undo. Editing an imported playlist makes Vela's own copy; the original M3U8 file is never written to, and you can go back to it.
- A queue panel you can reorder and drop songs onto. The queue and the position in the song come back after a restart.
- Lyrics from `.lrc` or `.txt` files beside a song. If you allow it, Vela can also ask [LRCLIB](https://lrclib.net).
- Gapless playback, crossfade, loudness leveling, a ten-band equalizer, a choice of output device, and a sleep timer.
- Playlists and liked songs from YouTube, after signing in with your own browser, or from a link.
- Playlists from a file: M3U or M3U8, an [Exportify](https://exportify.app/) CSV, Spotify's own data download, or any CSV with a title and an artist column. Vela never talks to Spotify.
- Songs you have no file for can play from YouTube. Vela looks them up one at a time, when you play them, and lists the ones it is not sure about so you can check.
- Songs you played stay on disk up to a size you choose, so they start at once the next time. You can also download a song as a file.
- All playlists and likes can be exported as one CSV file. A single list, album or folder can be saved as CSV, or as M3U8 for other players.
- MilkDrop visuals, with two libraries of presets to download from inside Vela, and your own by dropping them on the page.
- Media keys, the system's media overlay, a tray icon on Windows, and a mini player that stays on top.
- Updates from inside Vela. It asks GitHub once a day, tells you when there is a new version, and installs it when you click.
- `Ctrl+K` finds any song, artist, album, playlist or command.
- Dark, light and system themes with seven accents, one of which follows the cover.

## Export

"Export playlists and likes" in Settings saves one CSV file. It has one row for each song of each playlist, with the columns Exportify uses: `Track URI`, `Track Name`, `Artist Name(s)`, `Album Name`, `Track Duration (ms)`, `ISRC`, `Added At`, and then `Playlist`, `File Path` and `Video ID`. Vela can import it again on another computer.

## Titles that show as boxes

Vela uses the fonts of your computer for Japanese, Chinese, Korean and other scripts. On Linux they may not be installed. Install Noto Sans CJK, which is `fonts-noto-cjk` on Debian and Ubuntu, and start Vela again.

## What Vela stores

Everything Vela writes is in one folder: `%LOCALAPPDATA%\Vela` on Windows, `~/Library/Application Support/Vela` on a Mac and `~/.local/share/Vela` on Linux.

| File | Holds |
| --- | --- |
| `settings.json` | Preferences, likes, pins, and the last queue |
| `playlists.json` | Playlists you made or edited |
| `history.jsonl` | Songs you played, for Home and the Logbook |
| `analysis/` | Waveforms and loudness |
| `lyrics/` | Lyrics found online |
| `milkdrop/`, `milkdrop.json` | MilkDrop presets you added, and your choices for them |
| `spotify.json` | Songs you imported that have no file yet, from anywhere |
| `covers/` | Covers from inside your files and from the internet |
| `catalog/` | Answers from MusicBrainz and ListenBrainz, for up to two months |
| `youtube/` | Songs you played from YouTube, up to 2 GB unless you change that |
| `youtube-login.bin` | Your sign-in. On Windows it is encrypted for your account, elsewhere only you can read the file |

Downloaded songs go to `Music\Vela`, or a folder you choose.

Playing your own files never goes online. Vela does for these:

- Covers and Discover: names of artists and albums, and what you type under All music, go to [MusicBrainz](https://musicbrainz.org). Covers come from the Cover Art Archive, similar artists from [ListenBrainz](https://listenbrainz.org). ListenBrainz also gets artists and song titles, to find the album of a downloaded song and to help out when MusicBrainz is busy. This is on unless you turn it off in Settings.
- Lyrics, if you turn them on: the song's title, artist, album and length go to LRCLIB.
- YouTube: signing in, reading your playlists, their covers, and playing or downloading songs you have no file for.
- MilkDrop: downloading a preset library from GitHub.
- Updates: asking GitHub for the newest version once a day, unless you turn it off in Settings.

More in [PRIVACY.md](../PRIVACY.md).

## A Spotify export on disk

Vela also reads a Spotify export laid out like this, and uses it when Vela itself is somewhere inside `<folder>`:

```text
<folder>/library/                            audio files
<folder>/library/_covers/<album id>.jpg      covers (optional)
<folder>/library/_playlists/*.m3u8           playlists (optional)
<folder>/catalog/spotify_unique_tracks.csv   titles and lengths
<folder>/catalog/spotify_library.json        album ids and dates (optional)
```

All of these are only read. For another place, pass `--data-root`, or `--library` and `--catalog`, or set `VELA_DATA_ROOT`, `VELA_LIBRARY` and `VELA_CATALOG`.

## Command line

```text
--view VIEW            home, discover, songs, liked, artists, albums, playlists, folders, hidden, search, sky, logbook, settings
--query TEXT           Open Search with this text
--select TEXT          Open a matching playlist, artist or album
--track TEXT           Play a matching song
--track-index N        Play the song at this position in the library
--show NAME            Open stage, mini, palette, queue, lyrics, shortcuts,
                       all-music or milkdrop-settings
--screenshot PATH      Save a picture of the window and close
--playback-log PATH    Append playback events to a file
--data-root, --library, --catalog PATH
--help, --version
```

To try things without touching your own settings, set `VELA_SETTINGS` to an absolute path. Everything in the table above then goes beside that file.
