# Strata

A small file manager for Linux and FreeBSD that takes its colours and icons from your desktop, and turns
files and folders into other formats from the right-click menu.

- **Wears your theme.** Under [Monolith](https://github.com/apolloKapa/monolith) it uses the
  shell's palette, roundness and font, and changes with them the moment you change them. Anywhere
  else it reads the GTK theme's colours, KDE's colour scheme, pywal, or the desktop's dark/light
  preference and accent colour.
- **Follows your icon set.** Folders, file types and toolbar glyphs come from the icon theme in
  use (with everything it inherits from), and flat single-colour sets are tinted to the text
  colour. Switch the set and the window switches too.
- **Converts.** Right-click → *Convert to*: sound (MP3, FLAC, OGG, Opus, M4A, WAV), video (MP4,
  MKV, WebM, MOV, GIF, or just its sound), pictures (PNG, JPG, WebP, AVIF, JPEG XL, …), documents,
  PDF pages. *Compress to*: ZIP, 7z, tar.gz/xz/zst, RAR. Archives convert into one another, and
  *Convert what is inside* turns a whole folder of music or pictures into a folder of another
  format. Nothing is ever written over: results get a free name beside the original. A song can
  become a video (cover art, waveform, visualiser), a video a GIF, WebP, contact sheet or an MP4
  small enough to send, and pictures or scanned PDFs give their text (OCR).
- **Compresses.** Right-click a video, song or picture → *Compress this video…*: lighter or
  smaller by three steps, or to fit a size (10 MB, 25, 50, 100 or your own), with a
  video's height to choose. The small one goes beside the original or takes its place (the
  original goes to the trash, Undo brings it back). What wouldn't get smaller is left alone.
- **Quick edits.** Right-click → *Edit*: turn photos (losslessly for JPEGs), remove their
  location and camera info, make a smaller copy to send; trim a song or video, even out its
  loudness. Undo brings the old file back.
- **Showing your screen.** Menu → *New window for presenting* (or `strata --present`): starts in
  your home folder, shows no previews, and leaves your tabs and settings as they are.
- **Archives as folders.** A ZIP, 7z, RAR or tar opens like a folder to look through and copy
  from.
- **Phones and cameras.** Android phones (MTP) and cameras (PTP) plugged in by USB are under
  Drives.
- **Tidying.** *What fills it* maps what takes the room in a folder; *Find copies* finds files
  that are there more than once. Properties → *Checksum* checks a download against the one its
  page gives.
- **The rest of a file manager.** Tabs, two folders side by side (F3), icon and list views,
  previews of pictures, videos and PDFs, a trash you can undo out of, drag and drop between
  folders, panes, tabs and the side bar, drives to mount and eject, a filter, type-to-find.

## With Monolith

Monolith's installer sets Strata up by default (Extras → Install Strata, or Packages → File manager): the release's build, or
built here when there isn't one, with its launcher entry, the "show in folder" service
(`org.freedesktop.FileManager1`, for browsers and the shell) and folders opening in it. Mod+E opens
it (`monolith files`).

## Without Monolith

Strata runs on any Linux desktop (GNOME, KDE, Hyprland, sway…) and on FreeBSD, in the colours of KDE, GTK or pywal
when there's no Monolith. One line installs it in your own folders, no password:

    curl -fsSL https://raw.githubusercontent.com/apolloKapa/monolith/main/monolith/native/strata/get.sh | sh

Add `-s -- --default` after `sh` to make it the app folders open in, or `-s -- --remove` to take it
out. It takes the newest release's build (checked against its checksum), or builds it from source
where that can't run (not x86_64, musl) when Rust is there.

## Build

    cargo build --release
    install -Dm755 target/release/strata ~/.local/bin/strata
    install -Dm644 data/strata.desktop ~/.local/share/applications/strata.desktop
    install -Dm644 data/strata.svg ~/.local/share/icons/hicolor/scalable/apps/strata.svg

Needs Rust 1.85 or newer. Runs on Wayland and X11.

## What converting needs

Strata uses the tools that are installed and greys out what it can't do, saying what is missing.

| For | Tool |
| --- | --- |
| Sound and video | `ffmpeg` |
| Pictures | built in for the common formats; ImageMagick or `ffmpeg` for the rest |
| ZIP, 7z | `7z` (or `zip` / `bsdtar`) |
| tar.gz, tar.xz, tar.zst | `tar` |
| RAR | `rar` to make them (RARLAB's own, not free software: *Compress to* → *RAR* says where your system has it), `unrar` or `7z` to open them |
| Documents (DOCX, ODT, PDF, …) | LibreOffice, and `pandoc` for Markdown and EPUB |
| PDF pages and text, splitting and joining PDFs | poppler (`pdftoppm`, `pdftotext`, `pdfseparate`, `pdfunite`) |
| Text from pictures and scans (OCR) | `tesseract` and its language data |
| Turning JPEGs without losing quality | `jpegtran` (libjpeg-turbo); without it they are saved again at high quality |
| Traced SVGs | `potrace` |
| E-books / fonts | Calibre (`ebook-convert`) / fontTools (`fonttools`) |
| Mounting drives | udisks2 (on FreeBSD: `bsdisks`; without it the mounted drives are still listed) |
| Phones and cameras | gvfs's MTP and gPhoto2 parts (`gio`), or `jmtpfs`, `simple-mtpfs`, `go-mtpfs` for phones (Linux only for now) |

### Your own converters

`~/.config/strata/converters.json` adds entries to the menu:

```json
[
  { "name": "Small MP3 for the phone", "from": ["flac", "wav"], "to": "mp3",
    "command": ["ffmpeg", "-i", "{in}", "-b:a", "96k", "{out}"] }
]
```

`{in}` and `{out}` are replaced with the file names. The command is run as it is written, with
no shell.

## Keys

| | |
| --- | --- |
| Ctrl+T / Ctrl+W | New tab / close tab |
| F3 | Two folders side by side |
| Ctrl+1 / Ctrl+2 | Icons / list |
| Ctrl+L | Type a path |
| Ctrl+F or / | Filter |
| Ctrl+H | Hidden files |
| Alt+← / Alt+→ / Backspace | Back / forward / up |
| Ctrl+C / X / V | Copy / cut / paste |
| Delete / Shift+Delete | To the trash / delete for good |
| Ctrl+Z | Undo |
| F2 | Rename |
| Ctrl+Shift+N | New folder |
| F4 | Terminal here |
| F9 / F11 | Side bar / details panel |
| Ctrl + wheel, Ctrl + +/- | Size |
| Alt+Enter | Properties |

Dragging moves; holding Ctrl while dropping copies.

## Licence

GPL-3.0-or-later, as the rest of Monolith's shell (`monolith/LICENSE`).
