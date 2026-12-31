# Virtual OBDX FT serial adapter

This is an offline FT-style adapter implementation for the simulated CAN wires. It identifies itself as virtual. The Rust package parses serial commands and observes completed frames. There is no canned IPC reply, PCM diagnostic responder or host diagnostic service allowlist. The selected network, client filters, frame format and emulated firmware determine what reaches the client.

For a reference test without a serial client, use the [in-process scenario](scenarios.md#select-a-reference-run).

### High-rate capture

A successful session on the Mac does not establish physical USB throughput. The desktop normally drains the worker on its 60 Hz schedule and the PTY flushes on enqueue. There is no measured device-side FIFO or silent loss simulation. The 64 KiB limit is a host disconnect rule. Treat throughput, loss and reordering as unverified on physical hardware. See [FT-09 and PTY-01](restrictions.md#virtual-adapter).

## Attach a local client on Mac

1. Start the emulator and press the ignition button. For an AJ reference run use the [Unused slots experiment](board_profiles.md), or start Strict with a PBL alone to test that path independently.
2. Open **View → Hardware Monitor** (⌘D) and check **Pins 3/11 → CAN1** before selecting **Open serial**. Copy the displayed path. Leave the app running. Dismissing the monitor keeps the port open.
3. Open that exact path in a local serial client in raw mode at 115200, 8 data bits, no parity, one stop bit, no flow control or terminal echo. The adapter starts in text mode. Send `ATI` or `DXI` followed by a carriage return to check the adapter connection.
4. Use **Close serial** to release the pseudo-terminal. The path can change when reopened. A session restore closes the live client connection. Pausing the bench pauses CAN time and adapter response deadlines.

This is a user-space pseudo-terminal. macOS will not list it as a hardware USB serial device. A client must accept a device path or implement virtual-port discovery. The optional [Swift discovery helper](../full_emulator/macos/FR33VirtualPort.swift) checks the owner, current process and device number of the record in the per-user temporary directory. Use the returned path only while `isCurrent` is true. The helper does not open any port.

## Connector routing

The FT selects a connector pair. The virtual harness connects that pair to one controller. Neither the CAN identifier nor the diagnostic payload changes this choice.

| Client selection | Pins | Adapter rate | FR33 session |
| --- | --- | --- | --- |
| ELM, e.g. ATSP6 | 6/14 | 500 kbit/s for protocol 6 | CAN1 |
| DVI protocol 2 | 6/14 | 500 kbit/s by default | CAN1 |
| DVI protocol 4 | 3/11 | 125 kbit/s by default, 500 kbit/s with preset 6 | CAN1 by default, optional CAN0 |

The [OBDX Pro connector guide](https://obdxpro.com/introducing-the-obdx-pro-obd2-pin-guide/) and [DVI protocol reference](https://obdxpro.com/wp-content/uploads/2026/11/OBDX-Pro-DVI-Protocol-Reference.pdf#page=16) identify the two networks. [Preset 6](https://obdxpro.com/wp-content/uploads/2026/11/OBDX-Pro-DVI-Protocol-Reference.pdf#page=120) configures 500 kbit/s. The mapping after the connector is an emulator choice. The reference Mac client uses pins 3/11 with that preset and the supplied firmware communicates on CAN1. The earlier session selected inactive CAN0 for every protocol 4 command.

To keep 3/11 separate, close the port and choose CAN0 beside **OBDX FT**. The lower wire picker operates the manual frame sender and fault controls only. The active serial line reports pins, wire and bit rate. Reopen the port for a new session. Selecting a rate never moves the cable. The two default routes give direct access to one virtual wire, without a gateway or duplicate transmissions. The library by itself still offers the original split layout through `Adapter::default()`. Set `Wiring` with `Adapter::with_wiring` when embedding it.

The [routing scenario](../example_assets/scenarios/ft-routing.ipc) sends the same Tester Present through three setups. With the reference PBL, CAN1 at the correct speed gets both a local adapter acknowledgment and a firmware reply. A deliberate CAN0 selection shows an inactive receiver. The default protocol 4 speed on a 500 kbit/s bus increments `ftMiss` without putting a decoded frame on either wire.

```sh
target/release/full_emulator --pbl pbl.bin --silent --scenario example_assets/scenarios/ft-routing.ipc --artifacts route-test
```

## Components

| File | Responsibility |
| --- | --- |
| [Adapter](../packages/obdx_ft/src/lib.rs) | Serial input, virtual clock, outbound frame queue and inbound traffic observation |
| [Text mode](../packages/obdx_ft/src/elm.rs) | ELM subset, formatting, header and receive filter, timing and text replies |
| [Binary mode](../packages/obdx_ft/src/dvi.rs) | DVI framing, checksum, identity, network selection and filters |
| [Transport](../packages/obdx_ft/src/transport.rs) | Normal-addressing ISO-TP segmentation, reassembly, flow control and virtual timeouts |
| [Host bench](../full_emulator/src/bench.rs) | Enqueue on the selected virtual wire and feed completed traffic back |
| [Mac transport](../full_emulator/macos/VirtualSerial.swift) | PTY creation, raw-mode checks, disconnect and reconnection |

To reuse the adapter, depend on `obdx_ft` and `can`. Construct `Adapter::default()`, call `feed` with serial bytes and modeled milliseconds, drain outgoing frames with their channel and rate, call `observe` on completed wire events and `advance` as virtual time advances. Return bytes from `drain_output` to your own transport. The code requires no UI, file access or physical interfaces.

## Protocol coverage

- Text mode includes reset, virtual adapter identity, echo, line feed, spaces, headers, receive enable, receive address filter, CAN header, timeout, automatic formatting, flow control and protocol selection. `DXDP1` enters binary mode. Unsupported text commands return a question mark. The voltage and adapter identification are synthetic.
- Binary mode includes selected device queries, protocol 2 (pins 6/14) and 4 (pins 3/11), connection state, classic data framing, selected padding and automatic formatting options, filter configuration, short and long writes, short and long network data output, reset and connection echo. A write acknowledgement is an adapter-level event. It never guarantees a reply from the guest. See the [manufacturer's DVI reference](https://obdxpro.com/wp-content/uploads/2026/11/OBDX-Pro-DVI-Protocol-Reference.pdf) and [developer index](https://obdxpro.com/developers/).
- The default adapter rates are 500 kbit/s on protocol 2 and 125 kbit/s on protocol 4. The virtual board wires are configured separately. On the reference 500 kbit/s bus, a client using protocol 4 must configure the matching rate. A mismatched adapter does not deliver its frames and increments a separate rate rejection count.
- Automatic framing uses classic normal addressing and 12-bit lengths. The virtual adapter has millisecond scheduling resolution. Flow-control parameters outside the tested subset, multiple simultaneous diagnostic peers, 06 metadata, uncommon timing options and physical USB behavior need further work. See [the implementation ledger](restrictions.md) before interpreting timeouts.

## Binary receive format

The write acknowledgement and a network reply are independent. For example, a successful short write returns `20 01 00 DE`. The adapter may still hear nothing. A received CAN message produces a separate record with a four-byte big-endian CAN ID. The DVI body length includes the ID. The last byte makes the sum of the entire record equal to `FF` modulo 256.

| Receive setting | Bytes after the ID |
| --- | --- |
| `34 02 0B 00`, raw | Exactly one CAN data frame, including any PCI, sequence number or padding. The adapter does not reassemble or generate receive grants in this mode. |
| `34 02 0B 01`, single frame | The original ISO-TP protocol control information (PCI) byte and every remaining byte up to the received DLC. Transmit padding options do not change it. |
| `34 02 0B 01`, multiple frames | The original two first-frame PCI bytes, then exactly the length declared there. Consecutive-frame PCI and trailing padding are omitted. No partial record is sent. |

A padded two-byte reply on `728` begins `08 0C 00 00 07 28 02`. A 27-byte reply begins `08 21 00 00 07 28 10 1B`. The latter has 33 body bytes. Returning just 31 loses the first-frame header. The [DVI formatter](../packages/obdx_ft/src/dvi.rs) owns this layout. [ISO-TP transport](../packages/obdx_ft/src/transport.rs) retains the first CAN frame until the last fragment arrives. Formatted ELM text still receives the payload alone.

Captured FT records include short `08` replies and `09 10 05` for a 4,095-byte message. The model uses `08` up to 255 body bytes and `09` with a two-byte big-endian length above that. For assembled messages this puts the transition between 249 and 250 application bytes. That exact transition is tested synthetically and has not been measured on hardware.

### Flow control and reconnects

- Automatic transmit (`0F`) and receive (`0B`) can be set separately. With raw receive, the host sees the peer's flow-control frame and an automatic write can still use it. After the first frame, a segmented write waits for the configured peer. A second grant cannot cut short the separation between frames.
- With automatic receive and a matching FLOW filter, the configured `34/09` frame goes back on the same wire. For a finite block size, another grant follows each complete block if bytes remain. Zero allows the rest of the message in one block. See [ISO-TP frame types](https://docs.kernel.org/networking/iso15765-2.html#transport-protocol-and-associated-frame-types).
- Changing a format, filter, connection or bit rate can invalidate an unfinished message. See [FT-01, FT-04 and FT-08](restrictions.md#virtual-adapter) for the precise scope. A disconnected, malformed or timed-out partial reply never becomes a successful data record.
- The [DVI reset sequence](https://obdxpro.com/wp-content/uploads/2026/11/OBDX-Pro-DVI-Protocol-Reference.pdf#page=21) accepts two acknowledgement forms. The emulator answers `25 00 DA` with `35 00 CA`, resets to text mode and waits for the separate `ATZ` command. The text parser retains its virtual identity and existing line endings.

## Repeatable checks

Run `cargo test -p obdx_ft --locked --offline` for [synthetic framing and flow-control tests](../packages/obdx_ft/tests/framing.rs), including a transfer between two virtual adapters, and [adapter, timing and filter tests](../packages/obdx_ft/tests/adapter.rs).

[Session tests](../full_emulator/tests/session.rs) also verify a silent board produces no positive reply. The [Mac port test](../full_emulator/macos/Tests/SerialCheck.swift) opens only the PTY created by its own process. The test build uses its own per-process discovery filename. With the AJ profile it verifies ELM and DVI Tester Present, a multi-frame identification response, and binary reboot. The test compares the returned bytes to ten ordered CAN1 frames, including the flow-control grant. The identification value comes from the running guest. The synthetic case checks for silence from the missing peer. No physical ECU is required.
