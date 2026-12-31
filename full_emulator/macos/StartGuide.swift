import SwiftUI

enum Release {
    static let version = Bundle.main.object(forInfoDictionaryKey: "IPCRelease") as? String ?? "development"
    static let title = "Ford 2015 IPC Emulator   ·   " + version
}

/// First launch and File → Firmware Profile use exactly the same profile editor.
/// Choosing a route changes the boot field only. Coverage is an independent choice.
struct StartGuide: View {
    var pick: (Profile.Boot) -> Void
    var message: String
    var open: () -> Void
    var cancel: () -> Void

    private func route(_ path: Profile.Boot, _ icon: String, _ detail: String) -> some View {
        Button { pick(path) } label: {
            HStack(spacing: 16) {
                Image(systemName: icon).font(.system(size: 21)).frame(width: 32).foregroundColor(.signal)
                VStack(alignment: .leading, spacing: 5) {
                    Text(path.rawValue).font(.system(size: 14, weight: .semibold))
                    Text(detail).foregroundColor(.dim).multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").foregroundColor(.dim)
            }
            .padding(.horizontal, 12).frame(maxWidth: .infinity, minHeight: 68, alignment: .leading)
            .background(Color.panel).contentShape(Rectangle())
        }.buttonStyle(.plain)
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 13) {
            HStack {
                Text("Choose a boot path").font(.title2.weight(.semibold))
                Spacer()
                Text("FR33   /   " + Release.version).font(.system(size: 12, design: .monospaced))
                    .foregroundColor(.dim)
            }
            VStack(spacing: 1) {
                route(.pattern, "display", "Verify the processor and LCD with built-in color bars. No files required.")
                route(.application, "cpu", "Start at the application entry. Choose EXE and graphics files in BIN, VBF or ZIP format.")
                route(.reset, "power", "Start from your primary loader. A PBL alone can run with the display blank.")
            }.background(Color.edge)
            Text("Need files? Ford firmware lists the two tested FR33 IDs. Use Application only and the experimental Unused slots model for that pair.")
                .fixedSize(horizontal: false, vertical: true).font(.callout).foregroundColor(.dim)
            Divider()
            if !message.isEmpty { Text(message).foregroundColor(.amber) }
            HStack {
                FordFilesButton()
                Button("Open profile…", action: open)
                Spacer()
                Button("Cancel", action: cancel).keyboardShortcut(.cancelAction)
            }
        }.padding(22).frame(width: 558).background(Color.graphite).preferredColorScheme(.dark)
    }
}
