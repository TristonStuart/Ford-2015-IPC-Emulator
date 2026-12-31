# Mac desktop

## Run it

Start with [the first-run walkthrough](first_run.md) and [the compatibility matrix](compatibility.md).

For the prebuilt beta, [verify the Mac ZIP and review first-launch warnings](first_run.md#install-the-mac-zip). It includes the worker. For reference files, open **Help → Ford Firmware…** or **Ford firmware…** on the chooser or beside Image files. [Ford download steps](first_run.md#get-firmware-from-ford) explain the IDs, optional sign-in and file roles. Opening the browser and copying an ID are explicit actions.

For source builds, install stable Rust and Apple's Command Line Tools. On an Apple Silicon Mac with macOS 14 or newer, double-click [build-mac.command](../build-mac.command) or run `./build-mac.command` from the repository. Use `./build-mac.command --build-only` to build without launching. The app in `target/release/Ford 2015 IPC Emulator.app` contains its own Rust worker. Moving the entire app is sufficient.

On first launch, choose **LCD self-test** for a quick check, **Application only** for a direct start or **PBL reset** to use your primary loader. The Guide button reopens this selection. Configure the [image slots](load_firmware.md) for an instrument cluster. Open **File → Firmware Profile** to change them. A profile stores paths and configuration, so keep it local. The Mac app remembers your last applied profile. The optional `LocalProfile.json` used by private development builds is absent from public builds. No files are discovered by scanning Downloads.

Use **GT example** in the EEPROM row to try the [synthetic GT configuration](../example_assets/2015_mustang_gt/README.md). It is built into the worker. A saved profile records the choice without a file path. Use **×** to return to the erased chip or **Choose…** for your own file.

The primary loader, application and graphics pickers accept BIN, VBF or ZIP. Select **Check inputs** to see normalized lengths and CRC32 values before closing an active session. This opens a separate worker and leaves the current machine intact. **Review inputs…** similarly checks the selection before offering **Apply**. On a failed check, use **Back** to correct the files. Apply ends a running session, including its checkpoint, and starts with ignition off. Read [input checks and ZIP selection](load_firmware.md#check-a-set-before-boot) for role and size rules.

- **PBL reset** starts at the supplied reset vector. The application, graphics, data flash and EEPROM are optional. Leave out the application to test a PBL by itself.
- **Application only** uses the supplied EXE and leaves the PBL region erased. Choosing this mode excludes the PBL field from the launch arguments.
- **Strict** makes the processor handle modeled transfer errors. The current FR33 reference run repeats a [checkstop reset](emios.md#why-strict-mode-restarts). Choose **Unused slots** to test the [narrower hardware hypothesis](board_profiles.md) or **Compatibility** for general fallback. The footer reports which experiment is active. The advanced controls can attach two optional [I²C fixtures](dma.md). A successful picture in that mode cannot validate a boot failure or recovery hypothesis.

The app starts with the ignition off. The first press starts the session with power on, the next requests engine operation, and a third sends key-off. The worker stays powered so firmware can park the gauges, update memory and continue its shutdown sequence. The odometer can stay visible. **Session → End Session** removes virtual power and releases the worker. All writes are in memory. Opening a profile again reloads the original files.

**Timing and buses** selects [instruction costs](timing.md), oscillator and PLL timing, EEPROM cycle time, both peer rates and the [I²C1 devices](lighting.md). Earlier profiles open with fixed timing and a 2,000 µs EEPROM cycle. Profile files and screenshots cannot replace a selected input path through the save panels.

Use **Timing and buses → Choose log** for [recorded CAN input](recordings.md). A log-only session uses the start control to play or disconnect and displays its own input status on Signals.

For [firmware-controlled lighting](lighting.md), press **MyColor** beside the dial selector. Start in **Auto** with parking lights off for daylight. Enable the parking lights or select **Night** for MyColor. The two ranges retain their own [brightness settings](lighting.md#day-and-night). From left to right the swatches show the tachometer, speedometer and cabin preview. The panel exposes the virtual BCM's dimmer and parking lamps. To change colors, close the panel and use the wheel or arrow keys in the actual cluster's **Settings → MyColor** menu. Press OK to confirm. **Gauge Color** affects the faces. **Ambient Light** controls the cabin preview below the cluster. **Set MyColor** edits the guest's custom colors.

On Mac, firmware profiles with neither I²C choice field now start with the LED pair. For the earlier open-bus behavior, select **Firmware Profile → Timing and buses → I²C1 → Open**. The [device selection](lighting.md#select-the-experiment) changes guest-visible bus acknowledgements and timing. A saved explicit Open or Test pair still applies.

Open **View → Boot Diagnostics** for a fixed snapshot of the selected model and current observation. Later activity does not change a copied report. See [reporting](reporting.md) for the fields and privacy boundaries.

## Controls

| Action | Shortcut |
| --- | --- |
| Boot Diagnostics | ⌘I |
| Firmware profile | ⌘O |
| Cluster, Display, Signals | ⌘1, ⌘2, ⌘3 |
| Ignition button | ⌘Return |
| Wheel on Cluster or Display | Arrow keys, Return for OK, Escape for left |
| Pause or resume | ⌘P |
| One execution attempt while paused | ⌘. |
| Reset controller | ⌘R |
| Save or restore one in-memory checkpoint | ⌘K, ⌘J |
| Hardware monitor and virtual CAN | ⌘D |
| Start or stop a CAN recording | ⌘L |
| [Processor, one-shot stops and history](debugger.md) | ⌘B |
| Save the native LCD to PNG | ⌘S |

Use the wheel to dismiss any key-on prompts. On the tested configuration, highlight Gauge Mode, then press Right, Down, Down to reach Gauge Detail. Exact prompts and menu positions depend on the input files and module state.

**Cluster** reads the four coil pairs, indicator pins and framebuffer. The GT350 switch changes the printed scale and red zone. It does not change the firmware or remap the motor positions to match the labels. **Display** fits the native picture without changing its aspect ratio. **Signals** controls independent senders for the PCM, BCM, ABS, RCM and SCCM. A switched-off sender stops transmitting. The firmware decides how to handle it.

The [virtual FT adapter](adapter.md) is available through **Open serial** in the hardware monitor. Check **Pins 3/11** beside OBDX FT before opening the local PTY. The [FR33 routing](adapter.md#connector-routing) defaults to CAN1. For this wire choose 500 kbit/s in the client. The wire selector under the frame list controls manual traffic and faults separately. The hardware monitor shows current execution state and a rolling frame list. Freeze List holds the view while simulation continues. The list shows the newest 160 matches from a 1,200-row window. Use [the CLI CAN report](can.md) for the full log. Sending a frame queues it on a virtual wire. A wire with a disabled or mismatched receiver can still show transmitted traffic.

To record a complete boot, select the profile and press ⌘L before switching on ignition. Choose a new CSV. **Armed** changes to **REC** when the session starts. Press ⌘L again to finish. The hardware monitor shows the final row count and a link to the file. See [recording and replay](recordings.md) for the recording boundary and privacy notes.

The CAN selector also chooses the wire for **peer ACK**. Clear the checkbox to withhold acknowledgement from the cluster’s transmissions. The transmit error counter (TEC), missed attempts and receive FIFO losses are shown beside it. Select the checkbox again to let transmissions complete. A [repeatable peer-loss test](can.md#test-a-missing-acknowledgement) explains what this changes.

To exercise [bus-off](can.md#bus-off-and-recovery), arm the matching CAN stop in **Processor**, then turn on **TX fault** in the monitor. The counters distinguish recovery on the wire, a firmware reset of the controller and a reset of the whole MCU. Clear **TX fault** and resume to follow the next attempts. The fault setting persists across guest resets.

**File → Save Virtual EEPROM** creates a [local chip copy](eeprom.md) in either polarity. Only completed changes are saved. The desktop requires a new filename. Do not publish files containing personal vehicle data.

A checkpoint captures the guest RAM, CPU, timers, chip including pending work, wire queues, vehicle, wheel and display. Restore pauses at the saved position. It clears the monitor history and releases a physical key held while restoring. It cannot rewind external processes. Only the current session holds a checkpoint.

## Source layout

The GUI lives in [full_emulator/macos](../full_emulator/macos) and talks over private process pipes. It can be replaced without modifying a core crate.

| Change | File |
| --- | --- |
| Window and menus | [Main.swift](../full_emulator/macos/Main.swift) |
| Tabs, navigation, start control | [Shell.swift](../full_emulator/macos/Shell.swift) |
| Dial printing, bezels and pointers | [Cluster.swift](../full_emulator/macos/Cluster.swift) |
| Indicator silhouettes, positions and selector | [Telltales.swift](../full_emulator/macos/Telltales.swift) |
| Dial backlighting and independent cabin preview | [PanelLighting.swift](../full_emulator/macos/PanelLighting.swift) · [MyColor.swift](../full_emulator/macos/MyColor.swift) |
| Profile editor and input controls | [Controls.swift](../full_emulator/macos/Controls.swift) |
| Processor registers and stop controls | [Processor.swift](../full_emulator/macos/Processor.swift) |
| Peripheral groups, pinned comparisons and CSV | [Devices.swift](../full_emulator/macos/Devices.swift) |
| Timing controls and CAN playback | [TimingSettings.swift](../full_emulator/macos/TimingSettings.swift) · [Playback.swift](../full_emulator/macos/Playback.swift) |
| Private CAN and chip outputs | [VirtualCapture.swift](../full_emulator/macos/VirtualCapture.swift) · [ChipCopy.swift](../full_emulator/macos/ChipCopy.swift) |
| Debug display and bus viewer | [Inspector.swift](../full_emulator/macos/Inspector.swift) |
| Live assignments, analog codes and firmware preview | [Sensors.swift](../full_emulator/macos/Sensors.swift) |
| GUI timing and interaction | [Workbench.swift](../full_emulator/macos/Workbench.swift) |
| Image choices and process framing | [Session.swift](../full_emulator/macos/Session.swift) |
| Reusable Rust session endpoint | [session](../full_emulator/src/session/mod.rs) and [protocol notes](session.md) |

Run `./build-mac.command --test` to compile a separate test bundle, launch an offscreen window and capture the synthetic test under `target/mac`. Pass a private AJ/RH profile as the second argument for the development-board scenario. Captures can contain personal data and must stay out of version control. The app is locally signed for development. Distribution signing and notarization are separate release work.

### Sensors

Open **Signals → Sensors** for independent PCM gauge samples, oil pressure, idle notices and three analog inputs. Watch the live firmware display beside the controls. Option + arrows and Option + Return operate the wheel there. Unmodified arrows remain available to the sliders. The [sensor guide](sensors.md) explains timing, units and why direct fuel inputs can take time to move the needle.

### Review a reset or an outage

Open **View → Processor** with ⌘B and select **Events**. The [event log](debugger.md#event-history) shows the source tick, processor position and, for faults, the instruction that made the request. Choose **Save CSV** to keep the visible history. Exports from a live machine may include local run information.

### Compare registers across a reset

Open **Processor → Devices** and choose **Pin values**. Step or resume to a second stop. Changes appear in amber, with both sets of values side by side. **Save CSV** exports all six groups for comparison. [Repeat a single-instruction reset](debugger.md#device-registers) using the AJ application and Strict, or compare two of your own stops. Closing Processor removes the pin. Checkpoints are separate.

### Drive a timed speed change

Open **Signals → Drive**. Start the engine, navigate the firmware with the wheel or Option plus the arrow keys and Return, then choose an endpoint and **Run ramp**. Use **Hold speed** to end the change early. Selecting a preset only fills the controls. The [drive guide](driving.md) includes the exact Track Apps routes, three runnable scenarios, units and evidence limits.

### Inspect flash activity

Use **Hardware monitor** (⌘D). A [flash bank](code_flash.md) with activity shows its phase, programs and erased sectors, protected operations, failures, interruptions, waits and blocked reads. A separate row reports total CPU wait ticks. Take a checkpoint to compare a pending operation with a completed one. Restoring the checkpoint also restores the controller, pending bytes and deadlines. Ending the session discards changes to code flash.

When **Board estimate** is selected, the monitor also shows completed [graphics bus](quadspi.md#memory-mapped-bursts) activity. Hover over the graphics line for individual CPU and DMA read totals and wait ticks. A CPU read held by an unclocked peripheral is marked in the monitor and processor window.

### Copy internal data flash

**File → Save Virtual Data Flash** saves the committed 64 KiB array at the next worker reply. Choose a new filename. Staged, busy and suspended operations are absent from the copy. To resume an in-progress operation, use a checkpoint. A blank profile starts with erased bytes. Supply an earlier copy in the Data flash field to carry it into another run. [Controller model and limits](data_flash.md).

### Key-off traffic

On the Signals page, **Send after key-off** changes the simulated modules together. The default ten-second delay is provisional. [Compare standby and wake behavior](power.md) with other values. **Always** is useful for testing a busy network. A door, hood or lamp change can start a new interval, and hazards hold the network awake. The selector input, CAN playback and virtual serial adapter have separate paths.
