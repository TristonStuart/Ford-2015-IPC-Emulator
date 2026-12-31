# Reproducing a problem

1. Try [the built-in self-test](first_run.md) and record whether the LCD populates.
2. Identify the exact route, hardware model and timing. Include the ignition state, wheel inputs, speed setting and the smallest sequence that reproduces the issue. Compare firmware families by public part suffix only if useful.
3. On Mac, open **View → Boot Diagnostics** (⌘I). The snapshot stays fixed while the guest continues. Use **Copy diagnostic report**, then inspect the text before pasting. For an input check failure, the same button copies the selected configuration and failure category. Input failure text stays local.
4. In the CLI, get the build with `full_emulator --version`. Run your case with `--boot-status`. Share the short boot summary and the model name. Do not paste the entire terminal log.
5. State the result you expected, the result you saw, and whether the expectation comes from a physical observation, a previous build or a hypothesis. Include a [synthetic scenario](scenarios.md) when possible. Use the [issue template](../.github/ISSUE_TEMPLATE/bug_report.md) or a local note while reviewing.

## Privacy boundary

The report is generated from fixed choices and counters. It includes release, OS version, input types, timing model, bus rates, virtual time, activity counts, reset or stop category and a fault address when present. It excludes paths, profile names, free-form errors, chip contents, identifiers from vehicle data, input CRCs, serial data, frames and screenshots. Copying replaces the clipboard. No report is uploaded.

Keep raw captures, dumps, saved profiles, USB logs and identifying screenshots private. Use **Check inputs** locally if two installations disagree. A valid checksum establishes only what the loader saw. An application instruction retiring does not prove successful initialization. A model stop, a guest reset and a normal shutdown require different investigations.
