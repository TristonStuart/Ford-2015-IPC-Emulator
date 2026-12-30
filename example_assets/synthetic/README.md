# Built-in LCD test

The source is [synthetic.rs](../../full_emulator/src/synthetic.rs). It generates all inputs in memory at runtime. From the repository root, use `cargo run --release -- --frame bars.bmp`. No downloads or emulator-specific environment variables are needed.

## Offline wire example

[can.txt](can.txt) is an invented six-frame input. It contains no vehicle capture. Run this from the workspace root with a new report name.

```sh
cargo run --release -- --replay-can example_assets/synthetic/can.txt --can-report synthetic.csv
```

Each wire releases three frames. On CAN0, standard ID 0x111 wins ahead of 0x321 even though it appears second in the input file. CAN1 can transmit simultaneously. Its first frame is extended with the small numeric identifier 0x111. A remote request waits for that frame and intermission.

The built-in firmware only exercises display output. It does not initialize either FlexCAN controller. Accordingly the report shows `Inactive` at the guest receiver even though the wire timed each frame. See [CAN recordings](../../docs/recordings.md) to repeat the experiment with local firmware.
