# Build a Mac DMG

Open [Build Mac DMG](https://github.com/fvalle1/map-craft/actions/workflows/dmg.yml) in GitHub Actions, choose **Run workflow** and select `main`.

- **Preview** is the default. It needs no secrets. The app has an ad hoc signature and macOS may block it on another Mac. Pull requests that change the packaging or app icon also build a preview.
- **Distribution** requires the secrets below. Check **Sign with Developer ID and notarize for distribution** to sign the app and disk image, submit the DMG to Apple and staple the ticket. This option only runs on `main`. A signing or notarization failure stops the build.

## Preview releases

Every merge to `main` that changes the app publishes a GitHub **pre-release** named `preview-YYYY-MM-DD`, with `-<run number>` added for later releases on the same day. User decision, 2026-12-15.
- **Contents:** the DMG, its SHA-256 file, and notes listing the merged pull requests.
- **Not released:** merges that change only documentation (`docs/`, `agents/`, Markdown files).
- **Quick successive merges:** a newer merge cancels a build still running for an older one, so only the newest is published.
- **Weekly safety net:** a run every Monday at 06:00 UTC, skipped when `main` has not changed since the last preview.
- **Publishing by hand:** choose **Run workflow** on `main` and tick **Publish this build as a preview pre-release**.
- **Pull requests:** these never publish.

Previews are unsigned. Old previews are not deleted automatically.

## Refresh the preview link

GitHub [expires workflow artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts). Before the linked preview expires, run a new preview build on `main`. Check that the mounted app verification passed and that the artifact name ends in `-preview`.

Paste the public run URL into [nightly.link](https://nightly.link/) and copy the preview’s direct `.zip` link. Test it while signed out. Compare the ZIP’s SHA-256 with the artifact digest from the upload step, then verify the DMG [below](#download-and-verify).

Update [Try MapCraft](../../README.md#try-mapcraft), [Home](../../docs/wiki/Home.md) and [Getting Started](../../docs/wiki/Getting-Started.md). Update the same two pages in the [live wiki](https://github.com/fvalle1/map-craft/wiki). The public link expires with the artifact.

## Set up distribution

Export one **Developer ID Application** certificate with its private key from Keychain Access as a password-protected `.p12` file. In **Settings → Secrets and variables → Actions**, add these repository secrets.

| Secret | Value |
| --- | --- |
| `MACOS_CERTIFICATE_BASE64` | Base64 of the .p12 file. On macOS, `base64 -i DeveloperID.p12 \| pbcopy` copies it to the clipboard. |
| `MACOS_CERTIFICATE_PASSWORD` | Password used for that export |
| `APPLE_ID` | Apple Account email for notarization |
| `APPLE_TEAM_ID` | Developer team ID for the certificate |
| `APPLE_APP_SPECIFIC_PASSWORD` | [App-specific password](https://account.apple.com/) for notarization |

Keep the certificate and credentials out of the repository. See [GitHub’s certificate guide](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications) and [Apple’s distribution guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution).

## Download and verify

Download the artifact from the completed run and unzip it. In the extracted folder, run `shasum -a 256 -c *.dmg.sha256`. Open the DMG on an Apple Silicon Mac and drag **MapCraft** to **Applications**.

The workflow takes the version from [the desktop manifest](../../apps/mapcraft/Cargo.toml). It leaves publication to you. For a release, share the notarized DMG and checksum alongside the source for that commit.
