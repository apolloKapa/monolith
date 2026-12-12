# Strata

A small file manager for Linux that takes its colours and icons from your desktop, and turns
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
  format. Nothing is ever written over: results get a free name beside the original.
- **The rest of a file manager.** Tabs, two folders side by side (F3), icon and list views,
  previews of pictures, videos and PDFs, a trash you can undo out of, drag and drop between
  folders, panes, tabs and the side bar, drives to mount and eject, a filter, type-to-find.

## With Monolith

Monolith's installer sets Strata up by default (Extras → File manager): the release's build, or
built here when there isn't one, with its launcher entry, the "show in folder" service
(`org.freedesktop.FileManager1`, for browsers and the shell) and folders opening in it. Mod+E opens
it (`monolith files`).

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
| RAR | `rar` to make them, `unrar` or `7z` to open them |
| Documents (DOCX, ODT, PDF, …) | LibreOffice, and `pandoc` for Markdown and EPUB |
| PDF pages and text | poppler (`pdftoppm`, `pdftotext`) |
| Mounting drives | `udisksctl` |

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
