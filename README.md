<p align="center">
  <img src="crates/app/assets/icon/icon.png" alt="Reliure icon" width="112">
</p>

<h1 align="center">Reliure</h1>

<p align="center">
  <b>Your ebook library, and your e-reader.</b><br>
  A free desktop app to organise EPUB and PDF books and send them to KOReader.
</p>

<p align="center">
  <a href="https://github.com/agrison/reliure/releases/latest">Download</a> ·
  <a href="#install">Install</a> ·
  <a href="#build-from-source">Build from source</a>
</p>

Reliure is a desktop ebook library manager for readers who use [KOReader](https://koreader.rocks). Import your
books, fix their metadata, browse the covers, and send them to your e-reader over WiFi, in the folder
structure you want. It also keeps track of what is on the reader and what you are reading, and turns
KOReader's reading data (progress, highlights, ratings, statistics) into something you can browse.

Everything stays in a local SQLite database on your computer. No account, no cloud, no telemetry. Reliure only
goes online when you ask it to: looking up metadata, discovering public domain books.

Built in Rust with [GPUI](https://www.gpui.rs) (through [GPUI Kit](https://gpui-kit.com)). Interface in English,
French, German, Spanish and Italian.

Reliure is developed with the help of [Claude](https://claude.com/claude-code), Anthropic's AI assistant.

## Screenshots

<p align="center">
  <img src="screenshots/library-grid.png" alt="The library as a cover grid, with reading progress, ratings and an on-reader badge" width="860">
</p>

<table>
  <tr>
    <td width="50%"><img src="screenshots/library-by-author.png" alt="Cover grid sorted by author, with the authors in the sidebar"></td>
    <td width="50%"><img src="screenshots/fulltext-search.png" alt="Full-text search inside the books, with the places where the phrase appears"></td>
  </tr>
  <tr>
    <td align="center"><sub>Browse by author, series or tag; sort either way</sub></td>
    <td align="center"><sub>Full-text search inside the books</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="screenshots/dashboard-overview.png" alt="Dashboard: reading status, ratings, recent additions"></td>
    <td width="50%"><img src="screenshots/dashboard-reading.png" alt="Dashboard: KOReader reading statistics by weekday, hour and day"></td>
  </tr>
  <tr>
    <td align="center"><sub>Dashboard: your collection at a glance</sub></td>
    <td align="center"><sub>KOReader's reading statistics</sub></td>
  </tr>
</table>

## Features

- **Library**: import files or folders, by copying them into a managed library or by referencing them where
  they are. Metadata, authors, series, tags, language, identifiers and covers are extracted; duplicates are
  detected (same file, or same title and author across formats). Cover grid, list, authors, series and tags.
- **Watched folder**: books dropped into a folder are imported automatically.
- **Editing**: book by book, in a spreadsheet-like table, or in batches. Optionally written back into the EPUB
  so KOReader shows it too.
- **Dynamic shelves**: rule-based collections that fill themselves (tag, language, series, reading status,
  presence on the reader…).
- **Reading tracking**: unread, reading, finished or abandoned; progress by percentage or page; 1 to 5 stars.
  Syncing from KOReader only moves progress forward and never overwrites a rating or status you set by hand.
- **Annotations**: every highlight and note, grouped by book.
- **Files where you want them**: copy books into a managed folder, leave them where they are, or store them
  inside the database for a library in one file (and put them back on disk at any time). Moved your books to
  another disk? Point a book at its new place, or let Reliure find every moved file in a folder.
- **Built-in reader**: read an EPUB inside Reliure, in pages (one or two side by side) or as one scroll; table
  of contents, links and notes, bookmarks, search in the book, reading settings (font, size, spacing, width,
  page colours following the theme or paper / sepia / night), and it reopens where you left off. Highlights and
  notes made in KOReader show in the pages and in their own list. Double-click a book to read it. It never changes
  the progress KOReader reports. `reliure viewer <file.epub>` opens only the reader on any EPUB, without the
  library window (a book of the library reopens where you left it).
- **From the file manager**: right-click an EPUB or a PDF, then "Add to Reliure" or "Read in Reliure" (Finder
  services on macOS, the Explorer's menu on Windows, "Open With" on Linux), named in the system's language.
  `reliure add <file>…` does the same from a terminal; a Reliure already open gets the files.
- **Search**: instant search across titles, authors, series and tags, and optional full-text search inside the
  books, with the places where the phrase appears.
- **Dashboard**: counts, size on disk, reading status, formats, languages, top authors, additions per month, and
  KOReader's statistics: reading time by weekday and hour, a calendar heatmap, most-read books, a month-by-month
  timeline.
- **Send to KOReader**: wirelessly through the Calibre protocol, to the folder you define with a path template
  (or a per-book override). A `.reliure` inventory on the reader tells which books are already there, even after
  it disconnects.
- **OPDS catalogue**: the library served on your network for pull-based downloads: add its address as a catalogue in KOReader.
- **Online metadata**: Google Books, OpenLibrary and the BnF catalogue, editions side by side, a per-field merge,
  cover replacement.
- **Discover**: public domain books from [Project Gutenberg](https://www.gutenberg.org/) and
  [Standard Ebooks](https://standardebooks.org/), imported in one click.
- **Themes**: light, dark, system, and three more (Premium, Ocean, Sand).

Supported formats: EPUB (EPUB 2 and 3, `.kepub`, `.epub.images` and the like) and PDF, with an extensible format
system.

## Install

Download the package for your system from the [latest release](https://github.com/agrison/reliure/releases/latest).

| System | File | |
|---|---|---|
| **macOS** 13+ (Apple Silicon) | `Reliure-X.Y.Z-macos-arm64.dmg` | Open the `.dmg` and drag Reliure to Applications. |
| **Linux** x86_64 (glibc 2.31+: Ubuntu 20.04, Debian 11, Fedora 32 and later) | `Reliure-X.Y.Z-linux-x86_64.tar.gz` | Extract and run `./reliure`. |
| **Windows** 10 / 11 (x86_64) | `Reliure-X.Y.Z-windows-x86_64.zip` | Extract and run `reliure.exe`. |

Checksums are in `SHA256SUMS` (`shasum -a 256 -c SHA256SUMS`).

> [!NOTE]
> The app is not signed with a paid developer certificate, so the system warns you the first time:
> - **macOS**: right-click Reliure › **Open**, then **Open** again. On macOS 15+, if the button is missing:
>   System Settings › Privacy & Security › **Open Anyway**. Allow access to the local network when asked: it
>   is how Reliure reaches your e-reader.
> - **Windows**: SmartScreen › **More info** › **Run anyway**.

<details>
<summary>Linux: desktop integration and requirements</summary>

- To add Reliure to the application menu, copy `reliure` to `~/.local/bin/`, `reliure.desktop` to
  `~/.local/share/applications/` and `reliure.png` to `~/.local/share/icons/hicolor/256x256/apps/`.
- Requires the X11 libraries found on any Linux desktop (`libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0`),
  fontconfig and a Vulkan driver (Mesa).

</details>

### Where your data lives

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/reliure/` |
| Linux | `~/.config/reliure/` |
| Windows | `%APPDATA%\reliure\` |

The folder holds `library.db` (the database: books, settings, reading statistics), the cover cache, `logs/` and
the caches of the Discover catalogues. The books themselves live in the library folder you choose in Settings.
`RELIURE_CONFIG_DIR` points Reliure to another folder, handy to try it without touching your library.

## Build from source

Requirements:

- **Rust through [rustup](https://rustup.rs)**. The version is pinned by `rust-toolchain.toml` (GPUI needs a
  recent compiler); rustup installs it automatically.
  > With Homebrew, put `/opt/homebrew/opt/rustup/bin` **before** `/opt/homebrew/bin` in your `PATH`, otherwise
  > Homebrew's older Rust is used and the build fails.
- **macOS**: the Xcode Command Line Tools (`xcode-select --install`). Full Xcode is not needed.

```sh
git clone https://github.com/agrison/reliure.git
cd reliure
cargo run -p reliure --release
```

The first build takes a few minutes (GPUI); later ones are fast.

### Try it with a synthetic library

```sh
cargo run --release -p reliure-core --example make_library -- 10000 /tmp/reliure-demo
RELIURE_CONFIG_DIR=/tmp/reliure-demo cargo run -p reliure --release
```

(The example prints load, sort, filter and search timings on 10 000 fabricated books.)

### Development

```sh
cargo test --workspace                               # all tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

| Crate | Role |
|---|---|
| `crates/core` (`reliure-core`) | Everything but the UI: database, formats, import, KOReader, OPDS, Calibre protocol, search, metadata |
| `crates/app` (`reliure`) | The GPUI desktop application |

`vendor/gpui_renderer_d3d11` is a patched third-party crate, wired in through `[patch.crates-io]`, that lets the
Windows package be built from a Mac; `RELIURE_PATCH.md` explains the change.

### Packages

`./build.sh` makes the macOS, Linux and Windows packages from a Mac, in `dist/` (`./build.sh linux windows` for
some only, `--skip-checks` to skip fmt, clippy and tests). Prerequisites:

```sh
brew install rustup zig mingw-w64
cargo install cargo-zigbuild cargo-packager cargo-about --locked
```

`./release.sh --dry-run` shows what would be published on GitHub; without `--dry-run` it asks for confirmation.

## Name

*La reliure* is the French word for bookbinding: the craft of making a pile of pages into a book.

## License

Reliure is released under the [MIT License](LICENSE). The patched copy in `vendor/` keeps its original license
(Apache-2.0).

The packages also ship `THIRD-PARTY-LICENSES.txt`: the licenses of the components built into the app (Rust
crates, Lucide icons), generated by `packaging/third-party-licenses.sh` with
[cargo-about](https://github.com/EmbarkStudios/cargo-about).
