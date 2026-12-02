import SwiftUI
import AppKit
import DictaFlowUI

final class AppDelegate: NSObject, NSApplicationDelegate {
    // Closing the window must not end push-to-talk: the app keeps listening in the
    // background and the Dock icon brings the window back.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        true
    }
}

/// Dev aid: `DictaFlowApp --capture /tmp/window.png` renders the app's own window to a
/// PNG and quits. Useful because screen capture needs a permission this app does not
/// ask the user for.
import DictaFlowKit
import DictaFlowUI

enum DictaFlowKitBridge {
    static func activate(_ app: NSRunningApplication, timeout: TimeInterval) -> Bool {
        PushToTalk.activateAndWait(app, timeout: timeout)
    }
}

enum PushToTalkBridge {
    static var frontmost: String { PushToTalk.frontmostDescription }
}

enum WindowCapture {
    static func runIfRequested() {
        let args = CommandLine.arguments

        if let index = args.firstIndex(of: "--activate-test"), args.count > index + 1 {
            let bundleID = args[index + 1]
            // Never take focus in test mode — that is the situation during push-to-talk.
            NSApplication.shared.setActivationPolicy(.prohibited)
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                let front = NSWorkspace.shared.frontmostApplication?.localizedName ?? "?"
                AppLog.write("activate-test: front before = \(front)")
                guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first else {
                    AppLog.write("activate-test: \(bundleID) not running")
                    NSApp.terminate(nil)
                    return
                }
                let started = Date()
                let ok = DictaFlowKitBridge.activate(app, timeout: 6.0)
                AppLog.write(String(
                    format: "activate-test: %@ -> %@ after %.2f s, front now = %@",
                    bundleID, ok ? "front" : "failed",
                    Date().timeIntervalSince(started), PushToTalkBridge.frontmost
                ))
                NSApp.terminate(nil)
            }
            return
        }

        let settingsCapture = args.firstIndex(of: "--capture-settings")
        guard let index = args.firstIndex(of: "--capture") ?? settingsCapture,
              args.count > index + 1 else { return }
        let path = args[index + 1]
        if settingsCapture != nil {
            if let tabIndex = args.firstIndex(of: "--tab"), args.count > tabIndex + 1 {
                UserDefaults.standard.set(args[tabIndex + 1], forKey: "settingsTab")
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            let candidates = NSApp.windows.filter { $0.isVisible && !($0 is NSPanel) }
            let chosen = settingsCapture != nil
                ? candidates.first { $0.identifier?.rawValue.contains("Settings") == true || $0.title != "DictaFlow" }
                : candidates.first { $0.title == "DictaFlow" } ?? candidates.first
            guard let window = chosen,
                  let view = window.contentView?.superview ?? window.contentView else {
                FileHandle.standardError.write(Data("capture: no window\n".utf8))
                NSApp.terminate(nil)
                return
            }
            // 2× so the capture matches what a retina display shows.
            let scale: CGFloat = 2
            let pixels = NSSize(width: view.bounds.width * scale, height: view.bounds.height * scale)
            guard let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil,
                pixelsWide: Int(pixels.width),
                pixelsHigh: Int(pixels.height),
                bitsPerSample: 8,
                samplesPerPixel: 4,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: .deviceRGB,
                bytesPerRow: 0,
                bitsPerPixel: 0
            ) else { NSApp.terminate(nil); return }
            rep.size = view.bounds.size
            view.cacheDisplay(in: view.bounds, to: rep)

            // The window buttons are drawn by the window server, so they are missing
            // from this image. Draw their measured frames, for judging the layout.
            if ProcessInfo.processInfo.environment["DF_DEBUG_LIGHTS"] == "1",
               let context = NSGraphicsContext(bitmapImageRep: rep) {
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = context
                NSColor.systemRed.setStroke()
                for (index, rect) in WindowChrome.buttonRects(in: view).enumerated() {
                    let path = NSBezierPath(rect: rect)
                    path.lineWidth = 1
                    path.stroke()
                    let label = ["close", "min", "zoom"][min(index, 2)] as NSString
                    label.draw(at: NSPoint(x: rect.minX, y: rect.minY - 12),
                               withAttributes: [
                                   .font: NSFont.systemFont(ofSize: 8),
                                   .foregroundColor: NSColor.systemRed,
                               ])
                }
                NSGraphicsContext.restoreGraphicsState()
            }
            if let data = rep.representation(using: .png, properties: [:]) {
                try? data.write(to: URL(fileURLWithPath: path))
                print("captured \(path) \(rep.pixelsWide)x\(rep.pixelsHigh)")
            }
            NSApp.terminate(nil)
        }
    }
}

@main
struct DictaFlowAppApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @StateObject private var model = AppModel()

    init() {
        WindowCapture.runIfRequested()
    }

    var body: some Scene {
        // One main window: "New Window" is removed below, because a second one would
        // share the model and fight over the recorder. Closing it keeps push-to-talk
        // running; the Dock icon reopens it (WindowGroup does that reliably).
        WindowGroup("DictaFlow", id: "main") {
            ContentView()
                .environmentObject(model)
                .ignoresSafeArea(.container, edges: .top)
                .task { await model.prepare() }
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .defaultSize(width: 1080, height: 700)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button(model.screen == .recording ? "Aufnahme beenden" : "Aufnahme starten") {
                    Task { await model.toggleRecording() }
                }
                .keyboardShortcut("r", modifiers: [.command])
                .disabled(model.engineState != .ready || model.isTranscribing || model.pttHeld)

                Button("Audiodatei transkribieren …") { openAudioFile() }
                    .keyboardShortcut("o", modifiers: [.command])
                    .disabled(model.engineState != .ready || model.isBusy)
            }
            CommandGroup(after: .pasteboard) {
                Divider()
                Button("Transkript kopieren") { model.copyTranscript() }
                    .keyboardShortcut("c", modifiers: [.command, .shift])
                    .disabled(model.transcript.isEmpty)
                Button("Transkript sichern …") { model.saveTranscript() }
                    .keyboardShortcut("s", modifiers: [.command])
                    .disabled(model.transcript.isEmpty)
            }
            CommandGroup(replacing: .help) {
                Button("Protokoll öffnen") { model.openLog() }
            }
        }

        Settings {
            SettingsView()
                .environmentObject(model)
        }
    }

    @MainActor
    private func openAudioFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.audio]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await model.transcribeFile(url) }
    }
}
