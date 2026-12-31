import AppKit
import SwiftUI

/// Public part numbers for a reproducible application-only example.
/// Keep these labels out of the loader, model selection and CPU.
enum FordFiles {
    static let portal = URL(string: "https://www.motorcraftservice.com/Calibration")!

    enum Slot: String, Identifiable, CaseIterable {
        case application = "Application"
        case graphics = "Graphics"
        var id: String {
            switch self {
            case .application: return "FR33-14C026-AK"
            case .graphics: return "FR33-14C088-RJ"
            }
        }

        @MainActor func copy(to board: NSPasteboard) -> Bool {
            board.clearContents()
            return board.setString(id, forType: .string)
        }
    }
}

/// The same instructions are available before choosing a boot path,
/// while editing a profile, and from Help during a running session.
struct FordFilesButton: View {
    @State private var showing = false

    var body: some View {
        Button("Ford firmware…") { showing = true }
            .help("Find the two tested FR33 calibration IDs and open Ford’s website.")
            .sheet(isPresented: $showing) { FordFilesGuide() }
    }
}

struct FordFilesGuide: View {
    @Environment(\.dismiss) private var dismiss
    @State private var copied: FordFiles.Slot?
    @State private var copyFailed = false

    private func heading(_ text: String) -> some View {
        Text(text).font(.headline).foregroundColor(.signal)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Ford firmware").font(.title2.weight(.semibold))
                Text("Mustang FR33").foregroundColor(.dim)
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Divider()
            heading("1   Open Ford’s calibration lookup")
            Link(destination: FordFiles.portal) {
                Label("Calibration Files on motorcraftservice.com", systemImage: "arrow.up.right.square")
            }.help(FordFiles.portal.absoluteString)
            Text("Choose your country and language if asked. If Ford takes you to Home, select Site Features → Calibration Files. Sign in to Ford when prompted.")
                .fixedSize(horizontal: false, vertical: true)
            heading("2   Look up each ID separately")
            Text("Keep the hyphens and omit the file extension. Download each available ZIP or VBF using Ford’s site.")
                .fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 0) {
                ForEach(FordFiles.Slot.allCases) { slot in
                    HStack {
                        Text(slot.rawValue).frame(width: 104, alignment: .leading)
                        Text(slot.id).font(.system(size: 14, weight: .medium, design: .monospaced))
                            .textSelection(.enabled)
                        Spacer()
                        Button(copied == slot ? "Copied" : "Copy ID") {
                            copyFailed = !slot.copy(to: .general)
                            copied = copyFailed ? nil : slot
                        }.accessibilityLabel("Copy " + slot.rawValue + " ID " + slot.id)
                    }.padding(.horizontal, 12).frame(height: 39)
                    if slot == .application { Divider() }
                }
            }.background(Color.graphite)
            if copyFailed { Text("Select the ID and press ⌘C to copy it.").foregroundColor(.amber) }
            heading("3   Load the pair in Firmware Profile")
            Text("Choose Application only. Put each file in the row shown above. Keep the ZIPs compressed. Leave Data flash empty. Optionally choose GT example for the EEPROM.")
                .fixedSize(horizontal: false, vertical: true)
            Text("Select Unused slots (experimental), then Review inputs → Apply. Press the ignition button. If the start prompt appears, press Return for OK.")
                .fixedSize(horizontal: false, vertical: true)
            Divider()
            Text("For offline emulation only. Ford controls access and availability. The link opens your browser. The app sends no profile or vehicle data.")
                .font(.callout).foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
        }
        .padding(22).frame(width: 566).background(Color.panel).preferredColorScheme(.dark)
    }
}
