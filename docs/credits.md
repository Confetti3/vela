# Fonts, icons and libraries

| Asset | Where | Source | License |
| --- | --- | --- | --- |
| Hanken Grotesk (Regular, Medium, Bold) | `assets/fonts/` | Google Fonts | SIL OFL 1.1, text included |
| Departure Mono 1.500 (titles, captions, figures) | `assets/fonts/` | departuremono.com, by Helena Zhang | SIL OFL 1.1, text included |
| Pixelarticons 2.4.2 | `assets/icons/` | pixelarticons.com, by Gerrit Halfmann, recolored white and aligned to a twelve-pixel grid | MIT, text included |
| projectM 4.1.8, the MilkDrop engine | `vendor/projectM-4.dll`, and built for each Mac and Linux package | github.com/projectM-visualizer/projectm, changed and built by `tools/build-milkdrop.ps1` and `packaging/milkdrop.sh`, with GLEW, SOIL2, GLM, hlslparser and projectm-eval inside | LGPL 2.1; all texts in `vendor/` |
| Boat, telescope, compass, Stage, pin, heart, mug, queue and transport icons | `assets/icons/` | Drawn for Vela | Vela's own |

- The logo, boat, heart, posters, sea and sky are drawn in code (`src/logo.rs`, `src/pixel.rs`, `src/app/voyage.rs`). No other logo or artwork is bundled.
- The ruled grid, pixel type and stepped colors were inspired by the Mistral brand page. None of its marks, fonts, icons or pictures are used.
- Song names in scripts the bundled fonts lack use fonts already installed with the system, loaded only when the library needs them.
- Covers come from `library/_covers/<album id>.jpg` and are only read. An album id must be a single safe file name.
- Albums, artists and release dates come from [MusicBrainz](https://musicbrainz.org), whose core data is in the public domain (CC0). Similar artists come from [ListenBrainz](https://listenbrainz.org), which also helps out when MusicBrainz is busy, covers from the [Cover Art Archive](https://coverartarchive.org). The covers belong to their owners. Vela only shows them.
- The MilkDrop preset libraries are not bundled. Vela downloads them from the projectM project on GitHub when you ask for them.
- The pictures in `site/img/` show an invented music library, made by `tools/demo_library.py`.
- The Rust libraries Vela is built with, and their licenses, are in [libraries.txt](libraries.txt). Any download of Vela has to come with that file and the two texts in `vendor/`.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp) finds and fetches songs from YouTube. It is not bundled; you install it yourself.
- The Windows installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) and the AppImage with [appimagetool](https://github.com/AppImage/appimagetool).
- Vela is not made, endorsed or supported by Google, YouTube, Spotify or the makers of MilkDrop. Their names are only used to say what Vela works with.
