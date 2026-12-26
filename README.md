# DiskRinse

Find and clear what is filling your Mac.

**[Download the latest version](https://github.com/rabeeaali/diskrinse/releases/latest/download/DiskRinse.dmg)**
for macOS 12 or later on Apple silicon. Open the disk image and drag DiskRinse
to Applications. It is not notarized by Apple, so macOS blocks the first
launch until you allow it under System Settings → Privacy & Security.

![The DiskRinse window after a scan: 110.9 GB ready to clean, with what is safe to remove on one side and what is worth a look on the other](docs/screenshot.webp)

DiskRinse is a free, open-source disk cleaner for macOS. One scan measures
what is taking up space and shows it on one screen: caches and logs, Xcode
simulators, project build folders, large files, duplicates and apps you no
longer open. A disk map shows the rest folder by folder, and the uninstaller
removes an app together with what it left around the Mac.

Nothing is removed until you confirm it. Only data that tools rebuild or
download again is deleted for good. Anything you pick yourself, such as a
large file, a duplicate or an app, goes to the Trash, where it can be put
back.

The engine is written in Rust and the window is [Tauri 2](https://tauri.app).
Released under the [MIT license](LICENSE).
