import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SystemEvent: Identifiable {
    let id: UInt64
    let tick: UInt64
    let observed: UInt64
    let pc: UInt32
    let retired: UInt64
    let kind: String
    let reason: String
    let value: UInt64?
    let instruction: UInt32?
    init?(_ raw: Substring) {
        let f = raw.split(separator: "@")
        guard f.count == 9, let index = UInt64(f[0]), let t = UInt64(f[1]),
            let boundary = UInt64(f[2]), let address = UInt32(f[3]), let count = UInt64(f[4])
        else { return nil }
        id = index
        tick = t
        observed = boundary
        pc = address
        retired = count
        kind = String(f[5])
        reason = String(f[6])
        value = UInt64(f[7])
        instruction = UInt32(f[8])
    }
    private var label: String {
        switch reason {
        case "ControllerReset": return "FlexCAN reset"
        case "BusOff": return "Bus-off"
        case "McuReset": return "MCU reset"
        case "WaitingForSource": return "Waiting for source"
        case "StandbyWake": return "Standby wake"
        case "WatchdogExpired": return "Watchdog expired"
        case "WatchdogAccess": return "Watchdog access"
        case "ClockStopped": return "Clock stopped"
        case "ClockWaitEnded": return "Clock wait ended"
        case "DivideBy2": return "Divide by 2"
        case "DivideBy4": return "Divide by 4"
        case "DivideBy8": return "Divide by 8"
        default: return reason
        }
    }
    var text: String {
        guard let value else { return label }
        switch kind {
        case "LCD": return label + " · scan " + String(value)
        case "Clock", "Observe": return label + String(format: " · %.2f MHz", Double(value) / 1_000_000)
        case "Checkstop": return label + String(format: " 0x%08llX", value)
        default: return label + String(format: " · 0x%08llX", value)
        }
    }
    var csv: String {
        [String(id), String(tick), String(observed), String(format: "0x%08x", pc), String(retired),
         kind, reason, value.map(String.init) ?? "", instruction.map { String(format: "0x%08x", $0) } ?? ""]
            .joined(separator: ",")
    }
}

extension Reading {
    var events: [SystemEvent] {
        (fields["eventLog"] ?? "").split(separator: ",").compactMap(SystemEvent.init)
    }
    var eventCSV: Data {
        let header = "sequence,event_tick,observation_tick,pc,retired,kind,reason,value,instruction_pc"
        return Data(([header] + events.map(\.csv)).joined(separator: "\n").appending("\n").utf8)
    }
}

struct EventsView: View {
    let r: Reading
    @State private var message = ""
    private func export() {
        let file = NSSavePanel()
        file.title = "Save observed system events"
        file.allowedContentTypes = [.commaSeparatedText]
        file.nameFieldStringValue = "ipc-events.csv"
        let snapshot = r.eventCSV
        if file.runModal() == .OK, let url = file.url {
            do {
                try snapshot.write(to: url, options: .withoutOverwriting)
                message = "Saved " + url.lastPathComponent
            } catch { message = error.localizedDescription }
        }
    }
    private func cell(_ text: String, _ width: CGFloat) -> some View {
        Text(text).frame(width: width, alignment: .leading)
    }
    var body: some View {
        let items = r.events
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 14) {
                Text("\(items.count) retained   \(r["eventDropped"]) dropped")
                if message.isEmpty {
                    Text("Newest first · Hover for the observation boundary").foregroundColor(.dim)
                } else {
                    Text(message).foregroundColor(.dim).lineLimit(1).truncationMode(.middle)
                }
                Spacer()
                Button("Save CSV…", action: export).disabled(items.isEmpty)
            }.font(.system(size: 12))
            HStack(spacing: 10) {
                cell("No.", 42)
                cell("Event tick", 134)
                cell("CPU PC", 78)
                cell("Source", 86)
                cell("Instruction", 90)
                Text("Change")
            }.padding(.horizontal, 10).foregroundColor(.dim)
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(items.reversed()) { event in
                        HStack(spacing: 10) {
                            cell(String(event.id), 42).foregroundColor(.dim)
                            cell(String(event.tick), 134)
                            cell(String(format: "%08X", event.pc), 78)
                            cell(event.kind, 86).foregroundColor(.signal)
                            cell(event.instruction.map { String(format: "%08X", $0) } ?? "—", 90)
                            Text(event.text).lineLimit(1)
                                .foregroundColor(event.kind == "Checkstop" || event.kind == "ModelStop"
                                    || event.reason == "BusOff" ? .amber : .primary)
                            Spacer(minLength: 0)
                        }.padding(.horizontal, 10).frame(height: 24)
                            .background(event.id.isMultiple(of: 2) ? Color.white.opacity(0.04) : Color.clear)
                            .help("Observed at tick \(event.observed) after \(event.retired) instructions retired.")
                    }
                }.textSelection(.enabled)
            }.background(Color.graphite).overlay {
                if items.isEmpty { Text("Events appear after power-on.").foregroundColor(.dim) }
            }
        }.font(.system(size: 12, design: .monospaced)).frame(height: 360)
    }
}
