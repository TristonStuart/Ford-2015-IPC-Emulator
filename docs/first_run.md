# First run

The v0.1.0 beta targets the analog FR33 Mustang instrument cluster. Use the built-in program first. The emulator needs no physical IPC, USB adapter or internet connection. Firmware and vehicle files are not included.

## Install the Mac ZIP

For Apple Silicon Macs with macOS 14 or newer. The app and worker are bundled. No Rust or Xcode setup is needed for this download. **This beta has a local ad-hoc signature and is not notarized by Apple.** A normal first launch of a browser download may be blocked.

1. Get the **mac-arm64 ZIP** and **SHA256SUMS** from the same [project release](https://github.com/TristonStuart/Ford-2015-IPC-Emulator/releases). The source archives require a build. If the browser expands the ZIP automatically, keep the original ZIP for verification.
2. In Terminal, type `shasum -a 256 ` with a space at the end, drag the downloaded ZIP into the window, then press Return. Compare all 64 characters with the row for that exact filename in **SHA256SUMS**. Matching verifies file integrity against that reference. Trust the source separately. If the values differ, stop.
3. Expand the ZIP in Finder. Open **Quick Start.html** for the illustrated guide. Drag the complete **Ford 2015 IPC Emulator.app** into **Applications**. Double-click the app. An ordinary internet download confirmation can be acknowledged with **Open** if expected.
4. If macOS says it cannot verify the developer or check the app for malware, dismiss that alert. Only if you trust the source and checked the download, go to **Apple menu → System Settings → Privacy & Security**. Scroll to **Security** and look for this app’s name. Choose **Open Anyway** for this app, confirm the name and authenticate if prompted. This exception applies to that copy. [Apple’s first-launch guidance](https://support.apple.com/en-us/102445)
5. If the button is missing, it is normally available for [about an hour after the launch attempt](https://support.apple.com/guide/mac-help/open-an-app-by-overriding-security-settings-mh40617/mac). On [macOS 15 and later](https://developer.apple.com/news/?id=saqachfa), use System Settings for this review. A managed Mac may require help from its administrator. Leave system protections enabled.

**Stop if macOS reports that the app is damaged, contains malware or will harm your computer.** Do not override those alerts. Recheck the official release or report the issue. You can also inspect and build the source.

## Check the installation

**From source.** Install stable Rust 1.88 or newer and the platform linker. On the Mac, install Apple's Command Line Tools and run `./build-mac.command` in the unzipped folder. No Node, package manager or external Cargo libraries are needed. The [build guide](build_full_emulator.md) covers other systems.

**Mac check.** Choose **LCD self-test → Apply**, then press the lower-right ignition button. Expect color bars, a grayscale strip and the two physical dial faces. Use **⌘2** for a closer look at the display, **⌘1** to return. If a previous profile opens, use **File → Firmware Profile → Guide**.

**Terminal check.** In the repository folder run

```sh
cargo run --release --locked --offline
cargo run --release --locked --offline -- --version
cargo run --release --locked --offline -- --scenario example_assets/scenarios/lcd.ipc
```

Look for `PASS synthetic CPU and LCD`, the worker version and 13 passing scenario checks. The test program executes on the same CPU and display controller. It cannot validate an OEM boot or gauge calibration.

## Get firmware from Ford

This reference pair is for offline emulation of the FR33 cluster. It does not establish compatibility with a particular vehicle. Only use files you are authorized to obtain. Ford controls access and availability.

1. Open **Ford firmware…** on the boot chooser or next to **Image files** in **File → Firmware Profile**. From the main window use **Help → Ford Firmware…**. The IDs are also below.
2. Click [Calibration Files on motorcraftservice.com](https://www.motorcraftservice.com/Calibration). The Mac app opens the system browser only on request. No profile, VIN, images or credentials are passed to the site.
3. Select your country and language and choose **Submit** if prompted. The first visit can land on Ford’s home page. Under **Site Features** select **Calibration Files**, or reopen the same link. The U.S. site requested a Ford sign-in during verification. Sign in directly on Ford’s site if required.
4. Use **Copy ID** for one row. In Ford’s calibration file lookup, enter that one ID with hyphens, without `.ZIP` or `.VBF`. Request the download. Repeat for the other ID. If Ford requests a different format, follow the current instructions on the site.
5. Keep the two ZIPs. If your browser extracted them, use the corresponding VBF files instead. The tested files had these names.

| Emulator slot | Search on Ford | VBF inside the corresponding ZIP |
| --- | --- | --- |
| Application (EXE) | `FR33-14C026-AK` | `FR33-14C026-AK.VBF` |
| Graphics (DATA) | `FR33-14C088-RJ` | `FR33-14C088-RJ.vbf` |

**Graphics and Data flash are different slots.** Put the RJ file in Graphics. Leave Data flash empty unless you have a separate 64 KiB chip image. If a download contains a login page, a web error or an unsupported file, return to Ford. Renaming it to ZIP or VBF will not convert it. If access is unavailable, use the LCD self-test or an authorized local image set.

### Start with just those two files

1. In **File → Firmware Profile** (⌘O), select **Application only**. Choose the AK file for **Application** and the RJ file for **Graphics**. No primary loader is needed for this route. For the two-file test, clear any previous EEPROM, data flash, MCU ROM or CAN recording selections.
2. Explicitly select **Unused slots** for this reference test. It is experimental. **Strict** remains the default. Leave other settings at their defaults.
3. Choose **Review inputs…**. Expect the two slots to show **ZIP/VBF** or **VBF**. Check the roles and choose **Apply**. Press the ignition button at lower right.
4. Allow the firmware to initialize. If it shows **Press Brake to START** with **OK**, press Return. The reference pair reached the Main Menu. Missing vehicle configuration can change menu choices, warnings and units. A supported FORScan backup is optional.

For a terminal run, execute this in the source root with the corresponding local paths. These names are examples.

```sh
cargo run --release --locked --offline -- --application-only \
  --exe FR33-14C026-AK.ZIP --data FR33-14C088-RJ.ZIP \
  --assume-unused-writes --led-pair --boot-status --until-screen \
  --idle-ms 2100 --keys ok --frame menu.bmp
```

Use a new filename for the output. To investigate primary loader behavior choose the separate reset route below. The downloadable pair does not supply a PBL.

### Optional GT configuration

For a VIN-free example choose **GT example** on the EEPROM row before reviewing the profile. The guest starts with 4.3 mi, GT menu choices and Purple lighting. At key-on, clear prompts with Return. To see the main menu, use the virtual engine start and Left if needed. To see Purple, select night lighting. **×** clears the example and **Choose…** replaces it with your own file. See the [sample guide and CLI command](../example_assets/2015_mustang_gt/README.md).

## Pick the experiment

| Your goal | Boot path | What to supply |
| --- | --- | --- |
| Try a supported Ford distribution pair | Application only | Application EXE and graphics DATA, as BIN, VBF or supported ZIP |
| Run from reset | PBL reset | Primary loader. Add the matching application and graphics to try reaching a menu. |
| Observe a primary loader alone | PBL reset | PBL only. A blank display can be expected. |

[Compare tested combinations](compatibility.md) before choosing the hardware model. **Strict** is the default. **Unused slots** explicitly acknowledges writes to absent eMIOS slots and LIN1 filter registers. The model does not store the values. The reference menu runs needed 217 such acknowledgements. This assumption is unresolved. There is no automatic fallback.

## Load a set

1. Open **File → Firmware Profile** (⌘O) and choose the boot path. For Application only, the primary loader slot is omitted even if the saved profile has a PBL path.
2. Choose your [authorized local images](load_firmware.md). When using a combined archive, select it separately in each applicable slot.
3. For an EEPROM dump select logical or physical according to how it was saved. FORScan As-Built fills six option blocks and leaves the other words erased. Internal data flash is a separate optional 64 KiB input.
4. Choose the hardware model deliberately. To reproduce the tested AK/RJ menu select **Application only** and **Unused slots**. The Mac defaults to Fixed timing and LED drivers for a new firmware profile.
5. **Check inputs** inspects a draft independently. **Review inputs…** checks again and shows slot lengths and checksums before you can apply it. If it fails, go back and correct the file. Applying ends any current session and discards its checkpoint.
6. Press the ignition button. The next press starts the virtual engine. A third press requests key-off. Use arrows and Return for the wheel controls, and **⌘3** for simulated vehicle signals. Key-off permits the guest to shut down. **Session → End Session** cuts power. Save a separate chip copy first if you need virtual changes to persist.

## Interpret a blank display

Open **View → Boot Diagnostics** (⌘I) for a snapshot. The worker tracks whether any instruction retired in the application region since the latest reset. Five modeled seconds with no populated display prompts inspection. Timing continues unchanged.

| Observation | What to check |
| --- | --- |
| Input check failed | Check the required slot, container, size and EEPROM format. No instructions ran in the input checker. |
| No application entry observed | The loader or SRAM may still be active. Confirm the image pairing. Trying Application only is a different test. |
| Application entered with no populated LCD | Check DATA, graphics access and display layers in Hardware Monitor. |
| Checkstop reset or guest resets | Inspect reset cause, PC and device events. See [the disputed register map](board_profiles.md). A reset in the model is not proof of a hardware reset. |
| Unmodeled access or model stopped | Record the address and model selection. A paused worker can still be inspected. |
| IPC standby | The processor clock has stopped. See the [power guide](power.md) for wake inputs. |

For a report, click **Copy diagnostic report**. Read the text before submitting it. Include the steps, expected result and what you actually saw. Keep files, raw logs, profiles, chip copies, file checksums and any identifying images private. Nothing is sent by the app.

[Desktop reference](desktop.md) · [Command and session protocol](session.md) · [What the beta can verify](compatibility.md) · [Package reuse](use_packages.md)
