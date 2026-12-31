# First run

The v0.1.0 beta targets the analog FR33 Mustang instrument cluster. Use the built-in program first. The emulator needs no physical IPC, USB adapter or internet connection. Firmware and vehicle files are not included.

## 1. Check the installation

**Apple Silicon Mac, macOS 14 or later.** The local review package includes an illustrated **Quick Start.html** with synthetic screenshots. Move the entire app to Applications. This build uses a local development signature. A copy downloaded from the internet may be blocked by macOS. The source build is the supported starting point while release signing is pending.

**From source.** Install stable Rust 1.88 or newer and the platform linker. On the Mac, install Apple's Command Line Tools and run `./build-mac.command` in the unzipped folder. No Node, package manager or external Cargo libraries are needed. The [build guide](build_full_emulator.md) covers other systems.

**Mac check.** Choose **LCD self-test → Apply**, then press the lower-right ignition button. Expect color bars, a grayscale strip and the two physical dial faces. Use **⌘2** for a closer look at the display, **⌘1** to return. If a previous profile opens, use **File → Firmware Profile → Guide**.

**Terminal check.** In the repository folder run

```sh
cargo run --release --locked --offline
cargo run --release --locked --offline -- --version
cargo run --release --locked --offline -- --scenario example_assets/scenarios/lcd.ipc
```

Look for `PASS synthetic CPU and LCD`, the worker version and 13 passing scenario checks. The test program executes on the same CPU and display controller. It cannot validate an OEM boot or gauge calibration.

## 2. Pick the experiment

| Your goal | Boot path | What to supply |
| --- | --- | --- |
| Try a supported Ford distribution pair | Application only | Application EXE and graphics DATA, as BIN, VBF or supported ZIP |
| Run from reset | PBL reset | Primary loader. Add the matching application and graphics to try reaching a menu. |
| Observe a primary loader alone | PBL reset | PBL only. A blank display can be expected. |

[Compare tested combinations](compatibility.md) before choosing the hardware model. **Strict** is the default. **Unused slots** explicitly acknowledges writes to absent eMIOS slots and LIN1 filter registers. The model does not store the values. The reference menu runs needed 217 such acknowledgements. This assumption is unresolved. There is no automatic fallback.

## 3. Load a set

1. Open **File → Firmware Profile** (⌘O) and choose the boot path. For Application only, the primary loader slot is omitted even if the saved profile has a PBL path.
2. Choose your [authorized local images](load_firmware.md). When using a combined archive, select it separately in each applicable slot.
3. For an EEPROM dump select logical or physical according to how it was saved. FORScan As-Built fills six option blocks and leaves the other words erased. Internal data flash is a separate optional 64 KiB input.
4. Choose the hardware model deliberately. To reproduce the tested AK/RJ menu select **Application only** and **Unused slots**. The Mac defaults to Fixed timing and LED drivers for a new firmware profile.
5. **Check inputs** inspects a draft independently. **Review inputs…** checks again and shows slot lengths and checksums before you can apply it. If it fails, go back and correct the file. Applying ends any current session and discards its checkpoint.
6. Press the ignition button. The next press starts the virtual engine. A third press requests key-off. Use arrows and Return for the wheel controls, and **⌘3** for simulated vehicle signals. Key-off permits the guest to shut down. **Session → End Session** cuts power. Save a separate chip copy first if you need virtual changes to persist.

## 4. Interpret a blank display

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
