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

        guard let index = args.firstIndex(of: "--capture"), args.count > index + 1 else { return }
        let path = args[index + 1]
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            guard let window = NSApp.windows.first(where: { $0.isVisible }),
                  let view = window.contentView else {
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
        WindowGroup("DictaFlow") {
            ContentView()
                .environmentObject(model)
                .ignoresSafeArea(.container, edges: .top)
                .task { await model.prepare() }
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .defaultSize(width: 1080, height: 680)
        .commands {
            CommandGroup(after: .newItem) {
                Button(model.screen == .recording ? "Aufnahme stoppen" : "Aufnahme starten") {
                    Task { await model.toggleRecording() }
                }
                .keyboardShortcut("r", modifiers: [.command])
                .disabled(model.engineState != .ready)

                Button("Transkript kopieren") { model.copyTranscript() }
                    .keyboardShortcut("c", modifiers: [.command, .shift])
                    .disabled(model.transcript.isEmpty)
            }
        }
    }
}
