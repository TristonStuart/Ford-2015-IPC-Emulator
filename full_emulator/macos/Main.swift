import AppKit
import SwiftUI

@main
@MainActor
final class App: NSObject, NSApplicationDelegate, NSWindowDelegate {
    let model = Workbench()
    var window: NSWindow!
    var keys: Any?
    static func main() {
        signal(SIGPIPE, SIG_IGN)
        let app = NSApplication.shared
        let delegate = App()
        app.delegate = delegate
        app.setActivationPolicy(.regular)
        withExtendedLifetime(delegate) { app.run() }
    }
    func applicationDidFinishLaunching(_ notification: Notification) {
        let host = NSHostingView(rootView: Shell(model: model))
        let available = NSScreen.main?.visibleFrame.size ?? CGSize(width: 1360, height: 820)
        let size = NSSize(
            width: max(930, min(1320, available.width - 90)),
            height: max(610, min(800, available.height - 85)))
        window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
        window.title = Release.title
        window.titlebarAppearsTransparent = false
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = NSColor(calibratedWhite: 0.115, alpha: 1)
        window.contentView = host
        window.contentMinSize = NSSize(width: 930, height: 610)
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.center()
        makeMenu()
        keys = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { [weak self] event in
            guard let self else { return event }
            return self.handle(event)
        }
        #if BENCH_TEST
            NSApp.setActivationPolicy(.accessory)
            startTest(self)
        #else
            window.setFrameAutosaveName("FR33_Main")
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            model.beginClock()
            if !model.profile.complete { model.selection = true }
        #endif
    }
    func handle(_ event: NSEvent) -> NSEvent? {
        guard event.window === window, window.attachedSheet == nil,
            !event.modifierFlags.contains(.command), !event.modifierFlags.contains(.control)
        else { return event }
        // Sliders retain the unmodified arrows on the Signals page.
        // Always release a held key, even if Option was released first.
        if model.page == 2 && !(model.signalPage != .modules && event.modifierFlags.contains(.option))
            && !(event.type == .keyUp && !model.key.isEmpty) { return event }
        let name: String
        switch event.keyCode {
        case 123: name = "left"
        case 124: name = "right"
        case 125: name = "down"
        case 126: name = "up"
        case 36, 76: name = "ok"
        case 53: name = "left"
        default: return event
        }
        if event.type == .keyDown {
            if !event.isARepeat { model.keyDown(name) }
        } else if model.key == name {
            model.keyUp()
        }
        return nil
    }
    private func makeMenu() {
        let bar = NSMenu()
        func group(_ title: String) -> NSMenu {
            let root = NSMenuItem()
            root.title = title
            let menu = NSMenu(title: title)
            root.submenu = menu
            bar.addItem(root)
            return menu
        }
        func add(_ to: NSMenu, _ text: String, _ key: String, _ sel: Selector) {
            let i = to.addItem(withTitle: text, action: sel, keyEquivalent: key)
            i.target = self
        }
        let app = group("IPC")
        add(app, "About Ford 2015 IPC Emulator", "", #selector(about))
        app.addItem(.separator())
        app.addItem(
            withTitle: "Hide Ford 2015 IPC Emulator", action: #selector(NSApplication.hide(_:)),
            keyEquivalent: "h")
        app.addItem(
            withTitle: "Quit Ford 2015 IPC Emulator", action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q")
        let file = group("File")
        add(file, "Firmware Profile…", "o", #selector(profile))
        add(file, "Save LCD Image…", "s", #selector(export))
        add(file, "Start or Stop CAN Recording…", "l", #selector(recordCAN))
        add(file, "Save Virtual EEPROM (Logical)…", "", #selector(saveLogical))
        add(file, "Save Virtual EEPROM (Physical)…", "", #selector(savePhysical))
        add(file, "Save Virtual Data Flash…", "", #selector(saveFlash))
        file.addItem(.separator())
        file.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        let edit = group("Edit")
        for (s, k, a) in [
            ("Cut", "x", #selector(NSText.cut(_:))), ("Copy", "c", #selector(NSText.copy(_:))),
            ("Paste", "v", #selector(NSText.paste(_:))), ("Select All", "a", #selector(NSText.selectAll(_:))),
        ] {
            edit.addItem(withTitle: s, action: a, keyEquivalent: k)
        }
        let run = group("Session")
        add(run, "Cycle Ignition", "\r", #selector(power))
        add(run, "Pause or Resume", "p", #selector(pause))
        add(run, "Step Instruction", ".", #selector(step))
        add(run, "Reset Controller", "r", #selector(reset))
        run.addItem(.separator())
        add(run, "Save Checkpoint", "k", #selector(mark))
        add(run, "Restore Checkpoint", "j", #selector(restore))
        add(run, "End Session", "", #selector(disconnect))
        let view = group("View")
        add(view, "Cluster", "1", #selector(cluster))
        add(view, "Display", "2", #selector(display))
        add(view, "Signals", "3", #selector(signals))
        view.addItem(.separator())
        add(view, "Hardware Monitor…", "d", #selector(inspector))
        add(view, "Boot Diagnostics…", "i", #selector(diagnostics))
        add(view, "Processor…", "b", #selector(processor))
        view.addItem(
            withTitle: "Toggle Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)),
            keyEquivalent: "f"
        ).keyEquivalentModifierMask = [.command, .control]
        let windows = group("Window")
        windows.addItem(
            withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        windows.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        NSApp.windowsMenu = windows
        let help = group("Help")
        add(help, "Ford Firmware…", "", #selector(fordFirmware))
        NSApp.helpMenu = help
        NSApp.mainMenu = bar
    }
    @objc func fordFirmware() {
        guard window.attachedSheet == nil else { return }
        model.fordFiles = true
    }
    @objc func diagnostics() {
        guard window.attachedSheet == nil else { return }
        model.diagnostics = model.diagnosticSnapshot()
    }
    @objc func about() {
        NSApp.orderFrontStandardAboutPanel(options: [.applicationVersion: Release.version])
    }
    @objc func profile() { if !model.monitor && !model.processorPanel { model.selection = true } }
    @objc func power() { if !model.selection { model.power() } }
    @objc func export() { model.exportLCD() }
    @objc func recordCAN() { model.toggleRecording() }
    @objc func saveLogical() { model.saveChip(.logical) }
    @objc func savePhysical() { model.saveChip(.physical) }
    @objc func saveFlash() { model.saveChip(.dataFlash) }
    @objc func pause() { if model.connected { model.paused.toggle() } }
    @objc func reset() { if model.connected { model.reset() } }
    @objc func disconnect() { model.disconnect() }
    @objc func step() { model.step() }
    @objc func mark() { model.mark() }
    @objc func restore() { model.restore() }
    @objc func cluster() { model.page = 0 }
    @objc func display() { model.page = 1 }
    @objc func signals() { model.page = 2 }
    @objc func inspector() { if !model.selection && !model.processorPanel { model.monitor = true } }
    @objc func processor() { if !model.selection && !model.monitor { model.processorPanel = true } }
    func windowDidResignKey(_ notification: Notification) { model.keyUp() }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationWillTerminate(_ notification: Notification) {
        if let keys { NSEvent.removeMonitor(keys) }
        model.disconnect()
    }
}
