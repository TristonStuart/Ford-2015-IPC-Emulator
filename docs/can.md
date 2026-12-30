# Virtual CAN

The two FlexCAN controllers use independent registers, mailbox RAM, timers, interrupt lines and wires. Only CAN1 gets the built-in vehicle traffic. The selected firmware configures its own filters. No service or payload allowlist is applied.

## Run and inspect

Add `--can-report traffic.csv` to a run. Use a new path. Change a virtual wire with `--can0-rate 250000` or `--can1-rate 500000`. The host setting controls the other nodes' bit rate. The processor sets its own rate. Changing a wire does not edit the guest's clock registers.

The report contains one row per completed transmission, including traffic ignored by the processor. Ticks are at 64 MHz. Compare start and end ticks, channel number, sender, wire and controller rates, identifier, frame format, remote bit, DLC, payload, mailbox and result. The timer captures the start of the identifier. Report completion is at EOF. The next frame waits another three wire bits. The controller rate column is sampled at completion.

- **Received** and **Overrun** both transfer data. Overrun replaces an unserviced result.
- **Deferred** holds one new message for a locked buffer. A later matching arrival can replace that pending message.
- **Unmatched** means there was no matching mailbox. **Inactive** includes disabled, frozen or disconnected receiving logic.
- **RateMismatch** reports different programmed rates. No receiving mailbox is filled on that link.
- **Sent** indicates a completed outgoing data or remote frame. **Loopback** is local to the controller.

- **FifoOverflow** identifies a lost frame. It matched the FIFO, which was full, and no ordinary mailbox accepted it. This differs from replacing a previous mailbox value.
- **ResponseQueued** identifies an exact matching remote request. The subsequent answer has its own arbitration and transmission result.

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

In the compatibility run to the first populated screen there was one mismatched frame, at about 54 ms when AJ had divided the peripheral clock before reinitializing CAN1. There were 39 overruns between 230 and 284 modeled ms. These are observations in the virtual model. A physical capture is needed to establish how the actual vehicle times its startup traffic.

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
- [Hardware limitations](restrictions.md) distinguish the virtual link model from silicon. In particular, automatic retransmission and physical error signaling are incomplete. The code is offline. These observations cannot establish diagnostic or recovery compatibility.
