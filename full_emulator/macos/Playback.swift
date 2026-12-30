import AppKit
import SwiftUI

extension Profile {
    var hasLog: Bool { boot != .pattern && !(canLog ?? "").isEmpty }
    var replayOnly: Bool { hasLog && mixCAN != true }
    var logName: String { hasLog ? URL(fileURLWithPath: canLog ?? "").lastPathComponent : "No recording" }
    var playbackArguments: [String] {
        guard hasLog, let path = canLog else { return [] }
        var args = ["--replay-can", path]
        if mixCAN == true { args.append("--mix-vehicle") }
        if let wire = routeCAN { args += ["--replay-on", String(wire)] }
        return args
    }
}

struct PlaybackSettings: View {
    @Binding var selection: Profile
    private func choose() {
        let dialog = NSOpenPanel()
        dialog.title = "Select a CAN report or compact candump log"
        dialog.allowsMultipleSelection = false
        dialog.canChooseDirectories = false
        if dialog.runModal() == .OK, let url = dialog.url {
            selection.canLog = url.path
            selection.routeCAN = nil
            selection.mixCAN = false
        }
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text("CAN input").fontWeight(.medium)
                Text(selection.hasLog ? selection.logName : "Generated modules")
                    .lineLimit(1).truncationMode(.middle).foregroundColor(.dim)
                    .help(selection.canLog ?? "")
                Spacer()
                Button("Choose log…", action: choose)
                if selection.hasLog {
                    Button("Remove") { selection.canLog = nil }
                }
            }
            if selection.hasLog {
                HStack {
                    Picker("Route", selection: $selection.routeCAN) {
                        Text("As recorded").tag(nil as Int?)
                        Text("CAN0").tag(0 as Int?)
                        Text("CAN1").tag(1 as Int?)
                    }.frame(width: 218)
                    Spacer()
                    Toggle("Mix generated frames", isOn: Binding(
                        get: { selection.mixCAN == true }, set: { selection.mixCAN = $0 }))
                }
                Text("Only reroute a single-channel log. Reports exclude prior IPC output. All compact candump frames enter as external traffic. The rates above apply to playback.")
                    .font(.caption).foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

struct ReplayProgress: View {
    let state: Reading
    let name: String
    var body: some View {
        let count = state["logged0"] + state["logged1"]
        let sent = state["released0"] + state["released1"]
        return VStack(alignment: .leading, spacing: 6) {
            Text(name).lineLimit(1).truncationMode(.middle).font(.caption)
            ProgressView(value: Double(sent), total: Double(max(count, 1)))
                .progressViewStyle(.linear).tint(.signal)
            Text(count == 0 ? "Awaiting start" : "\(sent) / \(count) frames released")
                .font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
        }
    }
}

struct PlaybackPanel: View {
    @ObservedObject var model: Workbench
    var body: some View {
        let r = model.reading
        return VStack(alignment: .leading, spacing: 15) {
            HStack {
                Text("CAN recording").font(.title2.weight(.semibold))
                Spacer()
                Button("Change inputs…") { model.selection = true }
                Button("Hardware monitor…") { model.monitor = true }
            }
            Divider()
            ReplayProgress(state: r, name: model.profile.logName)
            ForEach(0..<2, id: \.self) { index in
                HStack {
                    Text("CAN\(index)").frame(width: 68, alignment: .leading)
                    Text("\(r["released\(index)"]) / \(r["logged\(index)"]) released")
                    Spacer()
                    Text("\(r["wire\(index)"] / 1000) kb/s")
                    Text("RX \(r["rx\(index)"])   TX \(r["tx\(index)"])")
                        .frame(width: 180, alignment: .trailing)
                }.font(.system(size: 13, design: .monospaced))
            }
            Text("\(r["logExcluded"]) previous IPC outputs excluded. The guest generates its own replies.")
                .foregroundColor(.dim)
            Divider()
            Text("Hardwired selector input").font(.headline)
            Picker("Selector pin", selection: Binding(
                get: {
                    let selector = model.inputs.values["selector", default: -1]
                    return selector > 0 ? 3 : selector
                },
                set: { model.set("selector", $0) })) {
                Text("Auto").tag(-1)
                Text("Park").tag(0)
                Text("Out of park").tag(3)
            }.labelsHidden().pickerStyle(.segmented).frame(width: 320)
            Text("The log supplies vehicle and wheel frames. The selector pin is a separate electrical input. To add live module or wheel frames, enable Mix generated frames in Timing and buses.")
                .fixedSize(horizontal: false, vertical: true).foregroundColor(.dim)
            Spacer()
        }.padding(28).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
