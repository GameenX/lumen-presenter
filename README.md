# Lumen Presenter

**Live presentation software for events and worship, written in Rust.**
Lyrics, Bible verses, slides and media on the audience screen, with a GPU compositor so the operator preview is exactly what goes out.

<!-- Add a screenshot or GIF here: run `lumen_presenter --screenshot docs/screenshot.png` -->
![Lumen Presenter](docs/screenshot.png)

## Features

- **Multilayer GPU compositor** (egui on wgpu): shader backgrounds (solid, gradient, radial, motion, media), props and overlays (logo, watermark, lower thirds, message banner), slide text with shadow and auto-fit, and an audience timer. Transitions are computed from timestamps, so any number of views render the same live state.
- **Multiple outputs**: operator preview, audience window, stage display and **NDI** output. The NDI runtime is loaded on demand; without it the app still runs.
- **Bible engine**: imports Zefania, OpenSong, OSIS, USFM and plain-text Bibles into one model stored in SQLite, with instant live lookup and search.
- **Import what you already have**: PowerPoint (`.ppt` / `.pptx`), **ProPresenter 7** libraries, playlists and themes (decoded straight from its protobuf files), and song lyrics pasted as plain text (recognises `Verse`, `Chorus`, `Coro`, `Estrofa`, `Puente`...).
- **Audio and video**: audio decoding with Symphonia and real-time playback with cpal; video through Windows Media Foundation.
- **Light and dark themes**, and a Windows installer plus portable build.

## Architecture

| Thread | Responsibility |
|---|---|
| UI / render | egui on wgpu: operator UI, compositor, output windows |
| Store | SQLite saves, Bible import and loading |
| Audio | Decoding plus the cpal real-time callback |
| Workers | Short-lived Bible search |
| NDI senders | One per NDI screen; drops old frames so rendering never blocks |

Source map: `compositor.rs` (layers and transitions), `gpu.rs` (background shaders), `ndi.rs`, `bible.rs`, `propresenter.rs`, `pptx.rs` / `ppt.rs`, `song_import.rs`, `audio.rs`, `media.rs`, `store.rs`, `ui/`.

## Download

Every push to `main` builds a release on GitHub Actions: **Lumen Presenter Setup.exe**, a standalone `.exe` and a portable `.zip`. Get them from [Releases](../../releases).

## Build from source

Requires a stable Rust toolchain (edition 2024).

```bash
cargo run --release
```

Windows installer:

```powershell
./make-installer.ps1
```

Optional: install the free [NDI Runtime](https://ndi.video/tools/) to enable NDI output.

## Built with

Rust · egui / eframe · wgpu · rusqlite · cpal · Symphonia · quick-xml · Windows Media Foundation · GitHub Actions

Developed with AI-assisted workflows (Claude Code); architecture, review and testing by me.

## Author

**Lucas Negro** · [LinkedIn](https://www.linkedin.com/in/lucas-negro-006b091ab/) · lcsnegro@gmail.com