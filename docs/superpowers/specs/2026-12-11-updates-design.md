# Updates from inside the app — short design

**Why.** Every new version means downloading an installer from GitHub and
reinstalling by hand, on both computers. A button in the app should do it.

**What (decided with the user).**
- Settings gets an "Updates" section with the version number and a
  **Check for updates** button. Nothing checks on its own (the user said no
  auto-check).
- When a newer version exists: "Version X is ready" and an **Update and
  restart** button, with download progress. Nothing restarts without that
  press, so a call is never cut off.
- Desktop only. The phone web app already updates itself (it's a web page).
- Free: GitHub releases on the public repo host the files.

**Non-goals.** Background checks, update notifications, release notes in the
app, paid code signing.

**Anti-goals.** Anyone other than us being able to push an update; an update
that can install an older version; anything that restarts the app by itself.

**Approaches considered.**
1. *Tauri's updater plugin, files on GitHub releases* (chosen). Built into the
   framework the app uses, verifies a signature on every download, free.
2. *Open the GitHub download page from a button.* No signing work, but it's
   still a manual reinstall — what the user wants to stop.
3. *Our own updater over the chat link.* Updates would come from each other's
   computer; far more work and a much bigger security surface.

**How (builder's calls, stated).**
- `tauri-plugin-updater`, endpoint
  `https://github.com/MarblesAreCools/yakluu/releases/latest/download/latest.json`,
  signature key public half in `tauri.conf.json`, private half only as the
  GitHub secret `TAURI_SIGNING_PRIVATE_KEY` (never in the repo).
  `requireSignedVersion: true`, so an old signed build can't be passed off as
  new.
- The Rust side owns the flow (`check_update`, `install_update` commands,
  progress as UI events, then restart); the page never sees the plugin.
- Releases are made on purpose: a version bump and a `v*` tag. A release job
  writes `latest.json` itself (Mac universal build for both `darwin-aarch64`
  and `darwin-x86_64`, the NSIS installer for `windows-x86_64`) and creates the
  GitHub release. Branch builds stay as they are.
- Windows updates use the `-setup.exe` (NSIS) installer, so the last manual
  install should be that one, not the `.msi`.

**Left to the user.** One last manual install of the first version with the
updater. Keeping a copy of the private key somewhere safe: GitHub secrets
can't be read back, and without the key no further updates can be signed.
