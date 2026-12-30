# Virtual CAN

The two FlexCAN controllers use independent registers, mailbox RAM, timers, interrupt lines and wires. Only CAN1 gets the built-in vehicle traffic. The selected firmware configures its own filters. No service or payload allowlist is applied.

[Recorded input](recordings.md) supports an earlier CAN report or timestamped compact candump data. The explicit replay rule for prior controller output is documented under LOG-01. The live wires never inspect diagnostic services.

## Run and inspect

Add `--can-report traffic.csv` to a run. Use a new path. Change a virtual wire with `--can0-rate 250000` or `--can1-rate 500000`. The host setting controls the other nodes' bit rate. The processor sets its own rate. Changing a wire does not edit the guest's clock registers.

The report contains one row per completed attempt, including traffic ignored by the processor. Ticks are at 64 MHz. Compare start and end ticks, channel number, sender, wire and controller rates, identifier, frame format, remote bit, DLC, payload, mailbox and result. The timer captures the start of the identifier. Successful transmission ends at EOF. Failed attempts end at the error delimiter. Intermission lasts three wire bits. The controller rate column is sampled at completion.

- **Received** and **Overrun** both transfer data. Overrun replaces an unserviced result.
- **Deferred** holds one new message for a locked buffer. A later matching arrival can replace that pending message.
- **Unmatched** means there was no matching mailbox. **Inactive** includes disabled, frozen or disconnected receiving logic.
- **RateMismatch** reports different programmed rates. No receiving mailbox is filled on that link.
- **Sent** indicates a completed outgoing data or remote frame. **Loopback** is local to the controller.
- **BitError** marks an interrupted local attempt. The row contains the mailbox’s intended frame for identification. Only the prefix and error flag appeared on the virtual wire.
- **FifoOverflow** identifies a lost frame. It matched the FIFO, which was full, and no ordinary mailbox accepted it. This differs from replacing a previous mailbox value.
- **ResponseQueued** identifies an exact matching remote request. The subsequent answer has its own arbitration and transmission result.

### Test a missing acknowledgement

On the Mac, open **Hardware monitor** with ⌘D, choose CAN0 or CAN1 below the trace and clear **peer ACK**. Re-enable the checkbox to restore the peer. In the CLI use `--no-ack 1` for CAN1 or `--no-ack 0` for CAN0. The default assumes healthy acknowledgement from a peer whose wire rate matches. A setting change applies on the next arbitration. The checkpoint stores this setting, including an attempt already in progress.

Only the reply to a local controller’s ACK slot is suppressed. The vehicle and adapter can still offer traffic. This is a fault experiment with an independently controlled ACK line. It does not disconnect every node or simulate physical damage. Disabling the host adapter alone leaves the wire’s ACK behavior unchanged. Loopback bypasses the external peer.

A failed attempt is reported as **MissingAck**, or **RateMismatch** when the controller and wire rates differ. The attempt occupies the bus through an active or passive error flag and delimiter. The transmit mailbox stays eligible and its completion flag remains clear. A successful attempt decreases the transmit error counter (TEC). The local controller must wait eight extra bit times after intermission when passive. External contenders can still transmit.

The [error module](../packages/mpc5606s/src/flexcan/errors.rs) implements the acknowledgement case in [PXD10RM §18.3.4.7](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=691) and the [CAN fault confinement rules](https://tekeye.uk/downloads/can2spec.pdf#page=27). A missing ACK adds eight to an active transmitter’s TEC. At 96 a warning can be raised. At 128, an isolated transmitter is error passive and further missing acknowledgements alone cannot drive it to bus-off. The ESR cause bits clear on CPU read. The separate interrupt flags clear by writing ones. Inspecting the counters or the [passive register view](../packages/mpc5606s/src/mmio.rs) does neither.

The [tests](../packages/mpc5606s/tests/acknowledgement.rs) cover event times, active and passive waveforms, interrupt masks, counter recovery, loopback, abort, snapshot replay and another node transmitting during suspension. CAN-03 and CAN-08 describe electrical and timing gaps. A controller transmitting at the wrong speed is approximated by missing acknowledgements. For one deterministic local transmitter fault see the next section. Competing error flags from peers are outside this model. In a CSV, `wire_bps` records the transmitting node’s rate, which can differ from the configured peer rate.

### Bus-off and recovery

In **Hardware monitor** (⌘D), select a wire and check **TX fault**. Clear it to restore normal transmit feedback. To catch the first occurrence, arm **CAN1 bus-off** or **CAN0 bus-off** in **Processor** (⌘B) first. The equivalent controls are `--tx-fault 1` in a launch profile and `tx-fault 1 1` followed by `tx-fault 1 0` in a [session](session.md). A transmitter must attempt a frame for this to have an effect.

The [wire](../packages/can/src/wire.rs) samples the fault at the start of a local transmission. It models a recessive readback of the reserved dominant control bit after arbitration. Count actual stuffed bits through that sample. The failed frame stops before the ACK slot, the error cause latches and the mailbox stays pending. The virtual adapter never receives that attempt as a valid reply. Incoming frames, arbitration losses and internal loopback are independent. This is an isolated test of one transmitter fault, with ideal peers. See CAN-09 in the [ledger](restrictions.md).

Under [CAN 2.0B fault confinement](https://tekeye.uk/downloads/can2spec.pdf#page=62), each such local failure adds eight to TEC. From zero, 32 consecutive failures cause bus-off. The controller stops participating and latches BOFF_INT. A guest ESR read clears the bit-error cause. The interrupt latch still needs a write. In bus-off the TX counter instead reports idle groups. See [PXD10RM 18.3.4.7](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=691).

The [recovery observer](../packages/mpc5606s/src/flexcan/recovery.rs) samples at the local bit rate. Eleven consecutive recessive samples complete one group. A dominant bit resets the partial group, leaving completed groups intact. Traffic therefore affects recovery time. At 128 groups automatic recovery clears the error counters and permits the pending mailbox to contend again. If [CTRL.BOFF_REC](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=688) was set at entry, the controller also needs firmware release. Release after the threshold requires another idle group. Once released, reasserting the bit only affects the next episode.

| Local case | First bus-off | What ended the episode |
| --- | --- | --- |
| [AJ application](../example_assets/scenarios/bus-off.ipc), RH DATA and Unused slots | 32 sampled failures on CAN1, no missed ACKs | The guest reset FlexCAN. The MCU continued. With normal feedback restored, transmission resumed. A replay from bus-off matched the CSV and LCD. |
| [PBL alone](../example_assets/scenarios/pbl-link.ipc), strict, generated modules off | A virtual Tester Present reply encountered 32 sampled failures | The guest requested an MCU software reset. With the fault cleared, a fresh in-process client received the same reply as in the healthy branch. |

These observations apply to the selected files, clock profile and simulated transceiver. No firmware addresses, timeouts or reset outcomes are selected by the emulator. The [controller tests](../packages/mpc5606s/tests/bus_off.rs) cover automatic and manual release, traffic during recovery, clock halt, one-shot interrupts and reset separation. The [scenarios](scenarios.md) run on the emulator only. They do not establish how a real cluster responds to any specific electrical fault.

Both cases use [passive device snapshots](debugger.md#device-registers). At the first stopped bus-off boundary, CAN1_ESR was `0x4026` in all three timing profiles. A guest read could clear error bits. The observer leaves that read for the firmware. The application returned to `0x0080` with the clock still enabled and no functional reset flags. The standalone PBL set RGM_FES to `0x0004` and the new reset state gated CAN1. On the fresh response the clock was enabled again. These register values are assertions for the reference inputs at those specific boundaries. They are never used to select a CAN response.

### Receive FIFO and remote frames

The guest selects FIFO reception with MCR.FEN. Its first eight mailbox slots become a six-entry queue, a host read window at offset `0x80` and eight table words at `0xE0`. A matching frame enters the FIFO before a regular mailbox is considered. A full FIFO can still deliver a matching data frame to a mailbox at index eight or higher. When enabled, timer synchronization moves from mailbox zero to eight.

| IDAM | Per table word | Comparison |
| --- | --- | --- |
| A | One | Standard or extended ID, format and remote bit |
| B | Two | Standard ID or 14 most significant extended bits, format and remote bit |
| C | Four | 8 most significant ID bits, including remote requests |
| D | None | Reject every FIFO candidate. The ordinary mailboxes remain available. |

With BCC enabled, each table word has its own individual mask. In legacy mode the first six use RXGMASK and the last two use RX14MASK and RX15MASK. IFRL bit 5 signals an available frame. Reading the frame or timer alone leaves it queued. Clearing bit 5 advances to the next frame and can immediately reassert the interrupt. Bits 6 and 7 are the four-entry warning and overflow indication.

A remote request that misses the FIFO can trigger a code-10 answer mailbox. The remote comparison uses the full ID and frame format. The guest supplies the outgoing data and length. After a successful answer, code 14 changes back to 10. Sending an ordinary remote request instead makes that mailbox receive-ready. See the [queue](../packages/mpc5606s/src/flexcan/fifo.rs), [ordered tests](../packages/mpc5606s/tests/fifo.rs) and [PXD10RM §§18.4.5–18.4.8.1](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=703). Timing assumptions are listed under CAN-06.

### What the reference run showed

The local PBL and AJ exercise distinct configurations. With the provisional oscillator and clock profile both settle at 500 kbit/s on CAN1. CAN0 remains disabled in the observed startup path.

| Stage | Source after peripheral division | Prescaler | Time quanta per bit |
| --- | ---: | ---: | ---: |
| PBL | 64 MHz | 8 | 16 |
| AJ | 16 MHz | 2 | 16 |

In the compatibility run to the first populated screen there was one mismatched frame, at about 54 ms when AJ had divided the peripheral clock before reinitializing CAN1. There were 40 overruns between 230 and 284 modeled ms. These are observations in the virtual model. A physical capture is needed to establish how the actual vehicle times its startup traffic.

In the pre-drive reference at `62954e2` with the original PBL and AJ/RH under Unused slots, the first menu had 221 successful outgoing frames. With CAN1 ACK suppressed from reset the same menu appeared with zero successful transmissions, 8,763 ACK errors and TEC 128. In a separate run, removing ACK after 3,550 ms for 400 ms stopped outgoing completions at 260. Restoring ACK gave 314 completions and TEC 74 after 450 ms, then TEC 0 after another 2,000 ms. Restoring the disconnected checkpoint and reconnecting reproduced the first 450 ms of traffic and LCD output exactly. This comparison applies only to this virtual link.

At the earlier CAN freeze checkpoint, in the application-only AK/RJ run with As-Built settings, one vehicle frame began at tick 20,736,001 while CAN1 was frozen. The controller became active at 20,745,388 before end of frame at 20,751,617. An earlier model checked only at completion and delivered this partial frame. Rejecting it as inactive moved the first populated scan from 87 to 88. The final menu pixels matched. Both As-Built file types, direct decoding and cached decoding gave identical results. The current input mix reaches scan 87 with identical XML and ABT output. The [freeze test](../packages/mpc5606s/tests/flexcan.rs) isolates this ordering without firmware.

## Reuse

Use `can::Frame::new` for standard data frames, `Frame::extended` for extended data frames and `Frame::remote` for remote requests. `Frame::id()` returns a u32. Use `is_extended()` to distinguish an extended frame with a small numeric ID. For remote frames the requested length is in `dlc()` while `data()` is empty.

```rust
use ipc_core::{Channel, Frame, Machine, Node};

fn queue_sample(machine: &mut Machine) {
    let sample = Frame::new(0x123, &[0x11, 0x22]).unwrap();
    machine.enqueue(Channel::Can0, Node::Adapter, sample);
}
```

Continue stepping and consume `event.traffic` for both buses. The legacy `event.transmitted` view carries CAN1 transmissions. `Machine::receive` delivers a completed frame to CAN1 immediately for device tests. It bypasses wire time. Use `enqueue` for a timed experiment. The host bench captures traffic only when `Bench::traffic` is enabled. Drain it between slices in long-running tools.

## Implementation

- [Frame](../packages/can/src/frame.rs) and [Wire](../packages/can/src/wire.rs) own serialization length, the classic CAN CRC sequence for stuffing, ordering and intermission. See the [Bosch CAN 2.0 specification](https://www.tekeye.uk/downloads/can2spec.pdf#page=44).
- [Controller](../packages/mpc5606s/src/flexcan.rs), [mailboxes](../packages/mpc5606s/src/flexcan/mailbox.rs) and [bit timing](../packages/mpc5606s/src/flexcan/timing.rs) follow [PXD10RM chapter 18](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=671), [peripheral set 2](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=181) and [interrupt vectors](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf#page=769). Individual ID masks and legacy global masks work independently of the interrupt mask. A read of a receive mailbox control word can lock it. A different control word or timer read releases that lock. A passive peek does neither.
- [Hardware limitations](restrictions.md) distinguish the virtual link model from silicon. Retransmission covers missing acknowledgements and the local TX feedback experiment. Reception errors, simultaneous error flags and the physical transceiver are still open. The code is offline. These observations cannot establish diagnostic or recovery compatibility.
