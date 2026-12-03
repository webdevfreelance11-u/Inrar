# InRar

InRar is a cross-platform archive manager with a WinRAR-style interface. It is built with Tauri 2, Rust and React/TypeScript. The archive engine runs heavy work in background threads and streams file data, so large archives do not freeze the window.

## Features

- Open, browse, test and extract:
  - ZIP / JAR (including AES-encrypted ZIP entries)
  - RAR (open/extract only; password supported)
  - 7z (including AES-256 and encrypted headers)
  - TAR, TAR.GZ/TGZ, TAR.BZ2/TBZ2, TAR.XZ/TXZ, TAR.ZST/TZST
  - single-file GZIP, BZIP2, XZ and Zstandard streams
  - ISO 9660 and Microsoft CAB images
- Create ZIP, 7z, TAR, TAR.GZ, TAR.BZ2, TAR.XZ and TAR.ZST archives.
- Password prompt with automatic retry when the backend reports `PASSWORD_REQUIRED`.
- WinRAR-style toolbar in the order Add, Extract To, Test, View, Delete, Find, Wizard, Info, VirusScan, Comment and SFX.
- File/Commands/Tools/Favorites/Options/Help menus, address bar, sortable/resizable file table, alternating rows, icons and native Windows styling with light and dark themes.
- Ctrl/Shift multi-selection, context menu, drag & drop, folder navigation inside archives, Recent files and Favorites.
- Extract dialog with destination, overwrite mode, selected-only/all and "archive named folder" options.
- Create dialog with format, compression level, password, split volumes and append support.
- Test report, text/image viewer, find, archive info/properties, delete and rename for ZIP archives.
- Progress dialog with percent, speed, elapsed time, remaining time and Cancel.
- Safe extraction: absolute paths, drive prefixes, `..` traversal, NUL bytes and alternate data streams are rejected.
- Single-instance behavior: opening an archive from Explorer or the shell loads it in the running window.

## Download

A one-page download portal is available at [`docs/index.html`](docs/index.html). When GitHub Pages is enabled with `/docs` as the source, it will be served at:

```text
https://webdevfreelance11-u.github.io/Inrar/
```

The Windows setup can be downloaded directly:

```text
https://github.com/webdevfreelance11-u/Inrar/raw/main/setups/InRar_0.1.0_x64-setup.exe
```

Installers for Windows, Linux and macOS are stored in the [`setups`](setups) folder and refreshed automatically by GitHub Actions. Tagged builds are also attached to the [v0.1.0 GitHub Release](https://github.com/webdevfreelance11-u/Inrar/releases/tag/v0.1.0).

## Building from source

Requirements:

- Node.js 22 or newer (LTS)
- Rust 1.90 or newer with the `msvc` target on Windows
- Visual Studio Build Tools with the C++ workload
- WebView2 runtime (installed by the NSIS installer when allowed)

```bash
npm install
npm run tauri build
```

To build only the NSIS installer:

```bash
npm run build:setup:nsis
```

The installer is written to:

```text
src-tauri/target/release/bundle/nsis/InRar_0.1.0_x64-setup.exe
```

Development mode:

```bash
npm install
npm run tauri dev
```

### Linux and macOS packages

The cross-platform build scripts are:

```bash
# Linux: AppImage + .deb
npm run build:setup:linux

# macOS: .dmg
npm run build:setup:dmg

# macOS with an explicit architecture, only when cross-compiling locally
npm run build:setup:dmg -- --target aarch64-apple-darwin
npm run build:setup:dmg -- --target x86_64-apple-darwin
```

GitHub Actions uses native macOS runners, so no explicit `--target` is needed there.

On Linux, install the Tauri system dependencies first:

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential curl wget file pkg-config \
  libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev libssl-dev \
  patchelf libfuse2 xdg-utils
```

### GitHub Actions

`.github/workflows/build.yml` builds the packages on native runners:

- Windows: NSIS `.exe`
- Linux: AppImage and `.deb`
- macOS: `.dmg` for Apple Silicon and Intel

It runs on a manual workflow dispatch or when a `v*` tag is pushed. Each platform's files are uploaded as a temporary GitHub Actions artifact, and tagged builds are also published as permanent assets on the GitHub Release for that tag. macOS DMGs are unsigned unless signing/notarization secrets are configured.

A second workflow, `.github/workflows/build-and-store-setups.yml`, builds the installers and copies them into the `setups/` folder on `main`, which is what the download portal links to. Both workflows use Node.js 22 and Node 24-compatible actions (`actions/checkout@v7`, `actions/setup-node@v7`, `actions/upload-artifact@v7`, `actions/download-artifact@v8`).

### Build installers with one command

With the [GitHub CLI](https://cli.github.com/) installed and authenticated (`gh auth login`), one command builds every installer on GitHub's runners:

```bash
# All platforms: Windows .exe, Linux .AppImage/.deb, macOS .dmg (arm64 + x64)
gh workflow run "Build installers" -f platform=all
```

Pick a single platform with `-f platform=windows`, `-f platform=linux`, `-f platform=macos` or `-f platform=linux-mac`. Follow the run and download the installers with:

```bash
gh run list --workflow "Build installers" --limit 1
gh run watch <run-id>
gh run download <run-id>
```

Without the CLI, open **Actions → Build installers → Run workflow** on GitHub and choose the platform.

To build and publish a permanent GitHub Release in one step, push a version tag:

```bash
git tag v0.1.1
git push origin v0.1.1
```

## Installer integration

The NSIS installer shows an **Associate InRar with these archive types** page. All associations and the **Add to Explorer right-click menu** option are checked by default.

Registered associations: `.zip`, `.rar`, `.7z`, `.tar`, `.gz`, `.tgz`, `.bz2`, `.tbz2`, `.xz`, `.txz`, `.zst`, `.tzst`, `.iso`, `.cab` and `.jar`. Each association uses the InRar icon embedded in the executable (Tauri's `fileAssociations` schema does not have an `icon` field, so the icon is registered by the NSIS template). ISO images use a dedicated `iso.ico` installed next to the executable, generated from the same artwork as the multi-resolution app icon (16-256 px in `icon.ico`, 16-1024 px in `icon.icns`).

Explorer commands added when the option is selected:

- Extract here
- Extract to `<folder>\`
- Add to archive...

The uninstaller removes the associations, context-menu entries and saved integration choices.

## Limitations

- RAR archives can be opened and extracted, but RAR archives cannot be created because the format is proprietary.
- Delete and rename are currently supported for ZIP archives only.
- TAR-family formats do not support encryption; the password field is ignored for those formats.
- VirusScan, Comment and SFX are informational placeholders because they have no backend service.
- Passwords are session-only and are never persisted.

## Project layout

```text
src/                 React/TypeScript user interface
src-tauri/src/       Rust commands and archive engine
src-tauri/windows/   Custom NSIS installer template
src-tauri/icons/     Multi-resolution application icons (16-1024 px) and iso.ico
icons/               Source artwork for the application icon
setups/              Installers published by GitHub Actions
```

## License

[MIT License](LICENSE)
