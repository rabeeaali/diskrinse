# DiskRinse

Find and clear what is filling your Mac.

DiskRinse is a disk cleaner for macOS. It measures what is taking up space,
shows it on one screen, and removes only what you tick. The scanning and
deletion engine is written in Rust, the window is [Tauri 2](https://tauri.app),
and the interface is plain HTML, CSS and JavaScript with no bundler and no npm
packages.

## What it does

| Tool | What it finds |
| --- | --- |
| **Smart Scan** | Runs every scanner and shows all the results on one screen. |
| **Junk & caches** | App caches, logs and crash reports, the Trash, installers left in Downloads, browser caches, Xcode's derived data, device support files and archives, and the download caches of package managers (Homebrew, Cargo, Yarn, Bun, Gradle, Composer, Go, Maven and others). |
| **Simulators** | Xcode simulator devices and the space each one holds, read through `xcrun simctl`. |
| **Project builds** | `node_modules`, Cargo `target`, `Pods`, `vendor`, `.next` and similar folders. A folder only counts when the marker file beside it proves what made it: a `target` folder with no `Cargo.toml` next to it is left alone. |
| **Large files** | Every file over 100 MB in your home folder. |
| **Duplicates** | Files over 1 MB with identical content, compared by content and not by name. One copy always stays in place. |
| **Disk map** | A size map of your home folder or the whole disk that you can drill into. |
| **Applications** | Uninstalls an app together with what it left around the Mac. Files that only look related are listed as uncertain and left unticked. |

## How it stays safe

A cleaner is one bug away from being a data-loss tool, so every removal goes
through a single module, [crates/core/src/safety.rs](crates/core/src/safety.rs),
and is checked against rules that do not depend on what the caller believes the
path to be:

- The path must be absolute, contain no `.` or `..`, and still sit inside your
  home folder after symlinks are resolved.
- The home folder itself, its standard folders, the direct children of
  `~/Library`, and anything inside a store of credentials, mail, messages or
  cloud-synced files are never touched.
- Permanent deletion is used only for data that tools rebuild or download
  again, and only on paths the scanners themselves produced. Anything chosen in
  the interface (large files, duplicates, apps, items in the disk map) is moved
  to the Trash, where it can be put back.

DiskRinse's own code makes no network requests, and the window's content
security policy only lets the interface talk to the app's own backend.

## Requirements

- macOS 12 or later
- [Rust](https://rustup.rs) (stable)
- Xcode Command Line Tools (`xcode-select --install`), for `codesign` and
  `swift`
- Python 3, only for building the disk image

## Build and run

```sh
cargo run --release -p diskrinse   # build and open the app
sh scripts/bundle.sh               # build dist/DiskRinse.app
sh scripts/bundle.sh --install     # also copy it to /Applications
sh scripts/make-dmg.sh             # build dist/DiskRinse-<version>.dmg
```

`make-dmg.sh` installs [dmgbuild](https://dmgbuild.readthedocs.io) into
`target/dmg/venv` the first time it runs. Nothing is added to the system.

### Signing

macOS remembers privacy choices such as Full Disk Access for a signature, not
for a name. `bundle.sh` therefore signs every build with the same self-signed
certificate, which `scripts/signing-identity.sh` creates on the first build in
`.signing/`. That folder is ignored by git: it holds a private key, so never
commit or share it.

The builds are not notarized by Apple. On a Mac other than the one that built
it, macOS blocks the first launch until you allow the app under System
Settings → Privacy & Security.

### Full Disk Access

DiskRinse works without it. The Trash, Safari's cache, Mail downloads and
device backups can only be measured, and other apps' containers only removed,
once DiskRinse is turned on under System Settings → Privacy & Security → Full
Disk Access.

## Development

```sh
# the engine's tests
cargo test -p diskrinse-core

# a read-only look at this Mac through the engine; deletes nothing
cargo run --release -p diskrinse-core --example probe

# the interface alone, on demo data
python3 -m http.server 4173 --directory ui
```

Opened in a plain browser at <http://localhost:4173>, the interface runs on the
made-up data in [ui/js/mock.js](ui/js/mock.js), so screens can be worked on
without scanning or deleting anything real.

## Layout

| Path | Contents |
| --- | --- |
| [crates/core](crates/core) | `diskrinse-core`: the scanners and the deletion rules. No dependency on Tauri. |
| [src-tauri](src-tauri) | `diskrinse`: the window and the commands that connect it to the core. |
| [ui](ui) | The interface. |
| [scripts](scripts) | Bundling, signing, the disk image and the icon. |

## Contributing

Changes are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to check
one before sending it and the rules that anything touching deletion has to
keep. To report a bug that could make DiskRinse remove something it should
not, see [SECURITY.md](SECURITY.md).

## License

DiskRinse is released under the [MIT license](LICENSE).

It is built on open-source libraries, each under its own license: mostly MIT
or Apache-2.0, with a few under BSD, ISC, Zlib, Unicode-3.0 and MPL-2.0.
`cargo tree` lists them, and `cargo metadata --format-version 1` gives the
license of each.
