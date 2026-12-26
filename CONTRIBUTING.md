# Contributing to DiskRinse

Thank you for wanting to improve DiskRinse. Bug reports, new junk catalog
entries and code changes are all welcome.

## Reporting a bug

Open an issue and say:

- your macOS version and whether your Mac is Apple silicon or Intel;
- whether DiskRinse has Full Disk Access;
- what you did, what you expected, and what happened instead.

Paths can give away names and projects. Shorten or replace any you would
rather not publish.

If the bug could make DiskRinse remove something it should not, do not open a
public issue. Follow [SECURITY.md](SECURITY.md) instead.

## Working on the code

You need macOS 12 or later, [Rust](https://rustup.rs) (stable) and the Xcode
Command Line Tools (`xcode-select --install`). While you work:

- `cargo run -p diskrinse` opens the app from source.
- `python3 -m http.server 4173 --directory ui` serves the interface alone, on
  the made-up data in `ui/js/mock.js`. Nothing real is scanned or deleted, so
  this is the place to work on screens.
- `cargo run --release -p diskrinse-core --example probe` prints what the
  scanners see on your Mac. It deletes nothing.

Do not try a change to deletion on files you care about. The tests build
throwaway folders for that, and yours should too.

## Before you send a change

Run the same three checks CI runs. All of them must pass:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Keep a change to one subject. Leave unrelated refactors, renames and
reformatting for a change of their own.

## Rules a change must keep

These are what make the app safe to run. A change that breaks one will not be
merged.

1. **Every removal goes through `crates/core/src/safety.rs`.** No other code
   deletes or trashes a file.
2. **Permanent deletion only acts on paths a scanner produced.** A path that
   arrives from the interface can only be moved to the Trash.
3. **The junk catalog only lists data some tool will rebuild or download
   again.** Anything a person might have made by hand does not belong in
   `crates/core/src/catalog.rs`.
4. **A build folder needs proof.** `projects.rs` only counts a folder when the
   marker file beside it shows what made it.
5. **Leftovers are never claimed on a guess.** What only looks related to an
   app is reported as uncertain and left unticked.
6. **A change to a deletion rule comes with a test**, including one for what
   must be refused.

## The interface

- Plain HTML, CSS and JavaScript: no bundler, no npm packages, no framework.
- Colours, spacing and corner sizes come from `ui/styles/tokens.css`.
- A new backend command also needs an answer in `ui/js/mock.js`, so the
  interface keeps working in a plain browser.
- The interface is in English.

## License

DiskRinse is released under the [MIT license](LICENSE). By contributing you
agree that your contribution is released under the same license.
