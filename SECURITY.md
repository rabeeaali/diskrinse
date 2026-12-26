# Security

DiskRinse deletes files, so a bug in it can cost someone their data. Reports
of that kind are handled before anything else.

## What to report privately

- A way to make DiskRinse delete or trash something outside what
  [crates/core/src/safety.rs](crates/core/src/safety.rs) allows: through a
  symlink, a crafted file or folder name, a race, or a path sent from the
  interface.
- A junk catalog entry or leftover rule that removes data a person cannot get
  back.
- Anything that lets the interface reach beyond the app's own commands.

## How to report

Use GitHub's private reporting: open the repository's **Security** tab and
choose **Report a vulnerability**. Please do not open a public issue for
these.

Include the DiskRinse version, your macOS version, and the steps that
reproduce the problem. A folder layout that triggers it is the most useful
thing you can send.

## Supported versions

Fixes are made on the latest release.
