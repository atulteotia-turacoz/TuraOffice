# Releasing TuraWord

TuraWord ships a macOS disk image (`.dmg`) and a Windows installer (`.msi`) with a portable zip.
`.github/workflows/release.yml` (at the root of the TuraOffice repository) builds and publishes them
when a `turaword-v<version>` tag is pushed. Signing is
optional: without certificates the packages still build and install, and people see the warnings
described at the end of this page.

## Build locally

Everything the app needs (fonts, translations, icons and libraries) is in `libs/` and `assets/` and
is compiled into the binaries, so a packaged app does not need the checkout at run time.
`.cargo/config.toml` points the build at `libs/craft-fonts` and `libs/craft-i18n`; the packaging
scripts also set `CRAFT_FONTS_REQUIRED=1` and `CRAFT_I18N_REQUIRED=1`, so a build that would miss
them fails instead.

### macOS

Needs Rust stable and the Command Line Tools (`codesign`, `hdiutil`, `lipo`, `plutil`); full Xcode
is only needed for notarization (`xcrun notarytool` and `stapler`).

```sh
packaging/macos/package.sh --arch aarch64     # Apple silicon only
rustup target add x86_64-apple-darwin
packaging/macos/package.sh --arch universal   # Apple silicon and Intel in one app
```

The output goes to `dist/release/` (set `DIST` to change it):

- `turaword-<version>-macos-<arch>.dmg`: `TuraWord.app` on a drag-to-Applications disk image;
- `turaword-cli-<version>-macos-<arch>.zip`: the command-line tool on its own.

Without `MACOS_SIGN_IDENTITY` the app is signed ad hoc. `--skip-build` repackages the binaries
already in `target/`.

### Windows

Needs Rust stable with the MSVC toolchain, the Windows SDK (`rc.exe`, and `signtool.exe` for
signing) and WiX v5 with its UI and Util extensions:

```powershell
dotnet tool install --global wix --version 5.0.2
wix extension add -g WixToolset.UI.wixext/5.0.2
wix extension add -g WixToolset.Util.wixext/5.0.2
pwsh packaging/windows/package.ps1 -Arch x64
```

The output goes to `dist\release\`:

- `turaword-<version>-windows-x64.msi`: the installer. It installs for the current user by default
  with no administrator rights, or for everyone on the computer if chosen;
- `turaword-<version>-windows-x64-portable.zip`: `turaword.exe` and `turaword-cli.exe`, to run
  without installing.

## Cut a release

1. Set the version in one place, `[workspace.package] version` in the root `Cargo.toml`
   (`cargo xtask version set 0.21.0`), and commit it.
2. Tag that commit and push the tag:

   ```sh
   git tag turaword-v0.21.0 && git push origin turaword-v0.21.0
   ```

The tag must be `turaword-v` followed by exactly the version in `TuraWord/Cargo.toml`; the workflow
stops otherwise. (A plain `v…` tag would be ambiguous in a repository that holds several apps.) The
release is named "TuraWord <version>" and is never marked as the repository's latest release, so
TuraWord's and the other apps' releases don't displace each other. It then:

| Job | Runner | Produces |
|---|---|---|
| `version` | ubuntu | checks the tag against `Cargo.toml` |
| `macos` | `macos-15` | `turaword-<version>-macos-universal.dmg`, `turaword-cli-<version>-macos-universal.zip` |
| `windows` | `windows-latest` | `turaword-<version>-windows-x64.msi`, `turaword-<version>-windows-x64-portable.zip` |
| `release` | ubuntu | `SHA256SUMS.txt`; creates the GitHub Release for the tag, or updates it, and uploads everything |

A version with a pre-release part (`0.21.0-rc.1`) is published as a pre-release. Running the
workflow by hand (Actions › Release › Run workflow) builds the packages as workflow artifacts;
give it an existing tag to publish that release again.

### What the updater needs

The app's updater (`libs/craft-libs/crates/update`, set up by `UPDATE_APP` in
`crates/ui-egui/src/lib.rs`) reads the latest release of `atulteotia-turacoz/turaword` and picks
the file named `<app id>-<version>-<os>-<arch>` with the app id `turaword`: on a Mac
`…-macos-universal.dmg` (then `-macos-aarch64`, `-macos-x86_64`), on Windows
`…-windows-x64.msi` or `…-windows-x64-portable.zip`. It checks each download against
`SHA256SUMS.txt`. Do not rename these files, and keep `packaging/macos/package.sh`,
`packaging/windows/package.ps1` and the workflow in step with `UPDATE_APP` if the app id changes.

Not done yet: releases are now made in `atulteotia-turacoz/TuraOffice` with `turaword-v…` tags,
but `UPDATE_APP` still names `atulteotia-turacoz/turaword`, and craft-update only reads a tag that
is a plain version or starts with the repository's name (`TuraOffice-v…`). Until craft-update
also accepts the app id as the tag prefix and `UPDATE_APP` names the new repository, the in-app
updater does not see the new releases.

An update is offered whenever a newer release has a matching file. Installing it inside the app
also needs signed builds: on Windows the updater only installs over a copy with a valid
Authenticode signature, and on macOS it only installs a bundle with a Developer ID signature from
the team the updater expects. Otherwise the prompt opens the release page for a manual download.

## Signing secrets

Add these as repository secrets (Settings › Secrets and variables › Actions). Each set is
optional. The compile steps never see them: a later step signs the binaries already built.

| Platform | Secrets | Effect |
|---|---|---|
| macOS | `APPLE_CERTIFICATE` (base64 of the Developer ID Application `.p12`), `APPLE_CERTIFICATE_PASSWORD` | signs the app, the CLI and the DMG with Developer ID and the hardened runtime |
| macOS | `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password), `APPLE_TEAM_ID` | with the certificate, also notarizes and staples the app and the DMG |
| Windows | `WINDOWS_CERTIFICATE` (base64 `.pfx`), `WINDOWS_CERTIFICATE_PASSWORD` | Authenticode-signs both exes and the MSI |
| Windows | `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT`, `AZURE_CERT_PROFILE` | the same through Azure Trusted Signing, used when there is no certificate file |

`packaging/macos/import-cert.sh` and `packaging/windows/sign.ps1` do the work; both print a warning
and carry on unsigned when their secrets are missing.

## What people see without signing

**macOS.** The app is signed ad hoc and not notarized, so Gatekeeper blocks the first launch:
"TuraWord" can't be opened because Apple cannot check it for malicious software (on older macOS,
"…from an unidentified developer"). To open it once:

- in Finder, right-click (or Control-click) `TuraWord.app`, choose **Open**, then **Open** again
  in the dialog; or
- after the blocked attempt, open **System Settings › Privacy & Security**, scroll to Security
  and click **Open Anyway** next to the message about TuraWord, then confirm. On macOS 15 and later
  this is the only way.

macOS remembers the choice; later launches open normally.

**Windows.** The MSI and the exes have no publisher, so Microsoft Defender SmartScreen shows
"Windows protected your PC". Click **More info**, then **Run anyway**. Installing for everyone on
the computer then shows "Publisher: Unknown" in the administrator prompt. Browsers may also warn
that the download is uncommon; keep it.

## Other packaging scripts

`packaging/linux/package.sh` (with `packaging/linux/flatpak-bundle.sh`), `packaging/web/package.sh`
and `packaging/freebsd/package.sh` still build locally, but the release workflow does not run them yet. The
`nightly*` scripts in `packaging/` belong to a nightly channel that no workflow uses;
`packaging/nightly-tests.py` keeps their tests.
