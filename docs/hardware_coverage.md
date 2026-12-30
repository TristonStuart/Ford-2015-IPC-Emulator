# Hardware coverage

The reference board is the FR33 cluster with a provisional MPC5606S-family model. No exact silicon revision has been confirmed. A normal boot tests a small subset of possible behavior. The [implementation ledger](restrictions.md) classifies specific host decisions and incomplete behavior.

| Subsystem | Evidence in this checkpoint | What is still open |
| --- | --- | --- |
| CPU | Mixed-width decoder, integer operations, memory transfers, condition flags, interrupts and normal startup execution. Local comparison to the earlier interpreter. | Independent instruction vectors, rare exceptions, reserved fields, cycle costs, alignment behavior and privilege semantics. |
| Reset | Synthetic program requests controller reset twice. The CPU restarts from the supplied entry. A separate program loops with no LCD. | Power rails, reset-domain retention, exact reset-cause registers, shadow configuration, wake and shutdown sequences. |
| Peripheral access | Strict mode traps the first unknown register. Compatibility mode reports fallback counts by address. | Strict mode currently stops at 0xC3FE0000 on the reference PBL. Model the clock generation block from its documentation and compare the next stop. |
| Memory | Raw slots, mixed sizes, guest-executed SRAM, EEPROM bit transactions and an in-memory chip. | Internal flash controller, memory faults, persistence across processes and snapshot/replay of in-flight operations. |
| Display | Synthetic color bars and reference firmware scanout. The first full-reset and Gauge Detail RGBA images matched the earlier model. | Physical reference measurements and uncommon DCU modes. |
| CAN | Standard data frame acceptance, interrupts, scheduled transmission, normal parked network and wheel input. | Wire timing, independent bus capture, multiple channel timing and controller fault states. |
| OBD and desktop | No host diagnostic adapter or graphical app in this checkpoint. | Planned separate adapter and host modules. No claim of diagnostic, programming or recovery compatibility. |

## Sources and interpretation

- [NXP VLE Programming Environments Manual](https://www.nxp.com/docs/en/reference-manual/VLEPEM.pdf) for instruction encodings and bit operations. The implementation covers a subset and also uses the earlier local emulator as a comparison.
- [NXP MPC5606S reference manual](https://www.nxp.com/docs/en/reference-manual/PXD10RM.pdf) for the provisional peripheral model, including the software watchdog, display controller and motor registers. See chapter 4 for watchdog counter and service behavior.
- [Microchip 93xx86 serial EEPROM reference](https://ww1.microchip.com/downloads/aemDocuments/documents/MPD/ProductDocuments/DataSheets/93AA86X-93LC86X-93C86X-16-Kbit-Microwire-Compatible-Serial-EEPROM-Data%2BSheet.pdf) for the assumed x16 Microwire behavior. Actual board timing and fitted part remain unverified.

Timing or results inferred from the prior simulator need independent physical validation before they can be treated as hardware measurements.
