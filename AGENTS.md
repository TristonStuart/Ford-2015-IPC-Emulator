# Working on the Rust emulator

Read [development log](docs/development_log.md), [architecture](docs/architecture.md) and [restrictions](docs/restrictions.md) before editing. The priorities are fidelity, speed, readable modular code and simple setup.

1. Start with `cargo test --workspace --locked --offline`. Use the synthetic VLE ROM in [synthetic.rs](full_emulator/src/synthetic.rs) for basic regressions.
2. Keep CPU behavior independent of the board, vehicle, GUI, filenames, hashes and known firmware addresses. Put address labels in [debugger](packages/debugger/src/symbols.rs). Observing a state must not change it. Preserve distinct full reset and application-only boot paths.
3. Never make a test pass by patching an image, changing a guest branch, replacing a response, injecting LCD pixels, or deriving virtual senders from the target under test. Distinguish host budget, missing hardware model, guest exception and guest reset.
4. Maintain accuracy records. Use the specific marker taxonomy in [the register](docs/restrictions.md) at each decision point, and keep IDs synchronized with the document. Explain the actual origin, observable consequence, affected source and test impact. A deliberate exclusion needs a design note. An implementation choice is not evidence about OEM hardware.
5. Keep real input files, paths, measurements with identifiers, and generated pictures outside source control. Only load explicitly selected files. All fixtures in tracked tests must be synthetic.
6. Use [the package guide](docs/use_packages.md) to find the appropriate owner. The core must compile without OS-specific code. Avoid new dependencies without a specific reason. Changes to clock, interrupt, CAN or storage behavior need tests that look at ordered events as well as outputs.
7. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` and workspace tests. Record meaningful changes, remaining assumptions and next steps in the development log. Include observed modes and verification limits. Review staged content. Publication requires a separate owner decision.

For desktop work, read [the host guide](docs/desktop.md) and [wire protocol](docs/session.md). Run `./build-mac.command --build-only` on Apple Silicon. Use Swift changes in `full_emulator/macos` for presentation, Rust in `full_emulator/src/session` for message transport, and the board packages for device behavior. Never add private profiles or window captures to Git.
