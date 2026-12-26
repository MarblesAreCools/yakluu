# Making a release

A release is what "Check for updates" finds. Nothing is released on its own:
pushes to branches only build and test.

1. Set the same new version (for example `0.2.0`) in all three places:
   `apps/yakluu/src-tauri/tauri.conf.json`, `apps/yakluu/src-tauri/Cargo.toml`
   and `apps/yakluu/package.json`. The test `versions_agree` fails if they differ.
2. Commit on `main`, then make the tag: either `git tag v0.2.0 && git push origin v0.2.0`,
   or on GitHub: **Releases → Draft a new release**, tag `v0.2.0` (created on
   publish) on `main`, then **Publish release**. The build adds the files to it
   about 20 minutes later.
3. The **build** workflow tests, builds both installers, signs the update files,
   writes `latest.json` (`apps/yakluu/scripts/latest-json.mjs`) and publishes the
   GitHub release. It fails, and publishes nothing, if the tag doesn't match the
   version or a computer's update file is missing.

The app only installs a release whose version is higher than its own.

## The phone web app

It's at https://yakstudios.github.io, from the repository `YaKStudios/yakstudios.github.io`,
which holds nothing else: a phone's pairing is kept for that address, and any other page
there could read it. After a release, publish it from `main`:
`apps/yakluu/scripts/publish-web.sh <a clone of that repository>`.
(The `publish-web` job does it by itself once `PAGES_REPO` and `PAGES_DEPLOY_KEY` are set.)

## The update key

Updates are signed with a private key kept only in the repository secret
`TAURI_SIGNING_PRIVATE_KEY` (no password). Only release (`v*` tag) builds get
it; branch builds make no update files (`tauri.branch.conf.json`). Its public half is in
`tauri.conf.json` under `plugins.updater.pubkey`. GitHub secrets can't be read
back, so the owner keeps a copy somewhere safe.

If the key is lost, no further update can be signed: make a new key with
`npx tauri signer generate`, put the new public half in `tauri.conf.json`,
replace the secret, and both computers install that release by hand once.
