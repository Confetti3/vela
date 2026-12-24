<div align="center">
  <a href="https://velakelpie.com"><img src="docs/img/banner.png" alt="Vela: Your music. Your crew. One more song."></a>
  <p>A pixel-art music player for Windows, Mac and Linux.<br>It plays the music files on your computer and songs from YouTube.</p>
  <p>
    <strong><a href="https://github.com/Confetti3/vela/releases/latest/download/Vela-windows.exe">Windows</a></strong>
    &nbsp; · &nbsp; <strong><a href="https://github.com/Confetti3/vela/releases/latest/download/Vela-mac.dmg">Mac</a></strong>
    &nbsp; · &nbsp; <strong><a href="https://github.com/Confetti3/vela/releases/latest/download/Vela-linux.AppImage">Linux</a></strong>
    &nbsp; · &nbsp; <a href="https://velakelpie.com">Website</a>
    &nbsp; · &nbsp; <a href="docs/guide.md">Guide</a>
    &nbsp; · &nbsp; <a href="https://x.com/kabiefox">Twitter</a>
    &nbsp; · &nbsp; <a href="https://ko-fi.com/confetti3">Support</a>
  </p>
</div>

![Home in Vela, in winter](site/img/winter.webp)

You don't need an account. Vela never changes your music files.

## Features

- **A voyage per song.** A pixel boat crosses the sea as the song plays, and the waves follow the music.
- **Your song is the seek bar.** You see its quiet and loud parts before you click.
- **Sky.** Every artist is a star, close to the ones that share your playlists. Click one to play it.
- **Discover.** New albums from artists you play, and well-known ones by artists like them. Look up any album and play it.
- **Drift.** When the queue ends, Vela keeps going with related songs from your library.
- **Logbook.** What you played, when and how much. It stays on your computer.
- **MilkDrop.** The old visuals, with thousands of presets you can download inside Vela.
- **Seasons and a crew.** Snow, leaves and petals pile up on the player. You unlock the crew by listening. You can turn both off.
- **Playlists.** Make your own, or import them from YouTube, M3U files, an [Exportify](https://exportify.app/) CSV or Spotify's own data download.
- **Folders.** Browse your music the way it is on disk. One click turns every folder into a playlist.
- **Hide what you do not use.** Buttons, tabs, columns and the parts of Home can all go. Right-click anywhere and open View.
- **Hide songs.** Songs you never want to hear stay out of lists and shuffle. You can bring them back.
- **The rest.** Gapless playback, crossfade, a ten-band equalizer, synced lyrics, media keys, a mini player, and `Ctrl+K` to find anything.

The [guide](docs/guide.md) has the full list, the shortcuts and where Vela keeps its files.

| Sky | Logbook |
| --- | --- |
| ![Sky](site/img/sky.webp) | ![Logbook](site/img/logbook.webp) |
| **Stage** | **Autumn** |
| ![Stage](site/img/stage.webp) | ![Home in autumn](site/img/autumn.webp) |

## Download

| System | File |
| --- | --- |
| Windows 10 and 11 | [Vela-windows.exe](https://github.com/Confetti3/vela/releases/latest/download/Vela-windows.exe) |
| macOS 11 and later, Apple and Intel chips | [Vela-mac.dmg](https://github.com/Confetti3/vela/releases/latest/download/Vela-mac.dmg) |
| Linux with glibc 2.35 or later | [Vela-linux.AppImage](https://github.com/Confetti3/vela/releases/latest/download/Vela-linux.AppImage) |
| Debian and Ubuntu | [Vela-linux.deb](https://github.com/Confetti3/vela/releases/latest/download/Vela-linux.deb) |

Vela has no paid certificate yet, so your computer warns you the first time:

- **Windows:** choose More info, then Run anyway.
- **Mac:** open Vela once, then allow it in System Settings under Privacy & Security.

Vela tells you when there is a new version and installs it when you click. The .deb is updated by hand.

It plays MP3, FLAC, Ogg Vorbis, WAV and M4A. It leaves out files it cannot read, such as Opus and raw AAC, and lists them in Settings.

## Songs from YouTube

This needs [yt-dlp](https://github.com/yt-dlp/yt-dlp#installation), a free program that Vela does not include:

```powershell
winget install yt-dlp.yt-dlp
```

On a Mac use `brew install yt-dlp`, and on Linux your package manager.

To bring your own playlists, sign in on the Import page. Google asks for a project of your own: turn on the YouTube Data API in it, make a client of the type Desktop app, and give Vela its JSON file. Keep that file to yourself. Google allows 10,000 units a day for each project. One page of 50 songs takes two, and Vela stops until midnight in California when they are used up. Please do not try to get around those limits.

YouTube's terms do not allow playing or downloading its songs with other programs, and most music there is under copyright. Only download what you have the right to keep. How you use Vela, your Google project and your account is up to you, and at your own risk.

For very large libraries, a service such as [Tune My Music](https://www.tunemymusic.com/) can copy your playlists to YouTube first. A playlist there holds 5,000 songs at most. Then import them here.

## Support Vela

Vela is free. If you like it, you can [buy me a coffee on Ko-fi](https://ko-fi.com/confetti3).

## Build it

You need Rust stable (edition 2024). On Linux you also need `libasound2-dev`, `libssl-dev` and `pkg-config`.

```sh
cargo build --release
cargo test
```

`packaging/` makes the installers: `windows.ps1`, `mac.sh` and `linux.sh` each on their own system, then `release.py` signs them for the updater and puts them on GitHub. `src/app/` holds the interface, one file per page or panel. `site/` is the website.

The interface owes a lot to [Spotifast](https://github.com/crmne/spotifast), which set the bar for how a fast native player should feel.

## License

[MIT](LICENSE). The bundled fonts, icons and projectM keep their own licenses, listed in [docs/credits.md](docs/credits.md).

Vela is not made, endorsed or supported by Google, YouTube or Spotify.
