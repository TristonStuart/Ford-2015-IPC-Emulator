# Local release rehearsal

## Candidate scope

Version `0.1.0-beta.1` is a developer beta for FR33. The root Cargo workspace supplies every crate version, `--version` and the Mac version string. The bundle uses the numeric part for Apple's short version. Increment `CFBundleVersion` in [Info.plist](../full_emulator/macos/Info.plist) for a new distributed build. See the [release notes](../CHANGELOG.md) and [compatibility matrix](compatibility.md).

| Platform | Local checks for this beta |
| --- | --- |
| Apple Silicon, macOS 15.5 | Rust 1.88 and stable, workspace tests, release worker, native window tests, offscreen synthetic startup, private reference profiles and package checks. The deployment target is macOS 14. |
| ARM64 Linux | Cross-built Rust 1.88 test binaries in a disposable Alpine Linux guest without networking or shared drives. Workspace tests and the LCD scenario passed. |
| x86-64 Linux | Rust 1.88 cross-target compile check. Native CI is configured. |
| x86-64 Windows | GNU cross-build, release worker version and LCD scenario under Wine. The installed Wine runtime lacks bcryptprimitives.dll for Rust test programs. Native Windows testing is pending. |

The source and Mac packages are separate outputs. Native CI status requires an actual run. [The workflow](../.github/workflows/rust.yml) has no release or upload job. Local VM and compatibility-layer checks are supplemental. A separate physical Mac and the downloaded, notarized app experience still need verification.

## Prepare the files

On Apple Silicon with a graphical login, Git, Apple's Command Line Tools, Rust, rustfmt and Clippy installed, review your changes and commit locally. From a clean checkout run

```sh
./tools/prepare-beta.command ../review-0.1.0-beta.1
```

The [script](../tools/prepare-beta.command) creates a new directory. It takes the exact Git archive of HEAD, extracts it in temporary storage and starts with an empty Cargo home and target. It checks formatting, lints, Rust tests, the synthetic native harness and the LCD scenario. The test uses its own serial discovery record and a blank profile. Only the chooser, Ford file instructions, synthetic cluster and synthetic diagnostics screenshots are copied. The build never searches for vehicle files.

The Mac ZIP contains the whole app, local illustrated guide, release notes, license and the [reviewed synthetic GT chip](../example_assets/2015_mustang_gt/README.md) under Examples. The packager checks the sample hash in the source and extracted Mac archives. Keep all other EEPROM images and personal configuration files out of the archives. Keep the worker inside the bundle. The source ZIP is a Git archive with its own first-run documentation. `BUILD.txt` identifies the version and revision. Run `shasum -a 256 --check SHA256SUMS` in the output folder after copying. Keep the temporary directory private. It contains test and compiler outputs.

## Before approving publication

- Compare `BUILD.txt` with the reviewed commit. Inspect both archive listings and the reachable Git history for private inputs, profiles, exports, captures and user paths. The only permitted binary chip image is the hash-pinned synthetic example. A private installed bundle must never be used as the distribution app.
- Exercise all [reference scenarios](scenarios.md) locally with the specified inputs. Review Strict reset, PBL-only operation, assumed writes, distribution images and any differences from the [validation notes](validate_accuracy.md).
- Before publishing the current ad-hoc binary, put the [first-launch instructions](first_run.md#install-the-mac-zip) and the SHA256SUMS download alongside it. The offline guide is readable before launching the app. If a future build is notarized, update the signing description and first-launch steps to match that build.
- Verify a new user can run the self-test without local images. Check profile selection, a deliberately invalid archive and a copied diagnostic report. Confirm the guide and matrix match the build.
- For a local review, leave `IPC_DEVELOPER_ID` unset. The app is ad-hoc signed. For an approved distribution build, setting that variable to a Developer ID Application identity selects hardened runtime signing with Apple's timestamp service. The release script does not submit anything for notarization. Separately follow [Apple's notarization procedure](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), validate the resulting app, staple the ticket, repackage it, and regenerate the checksums before testing a download on a clean Mac.
- Publication, a release tag, a remote branch update and notarization require a separate owner decision. No release script pushes or publishes.
