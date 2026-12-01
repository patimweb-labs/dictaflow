import SwiftUI
import AppKit
import DictaFlowUI

// Renders the design states off-screen so the layout can be checked as a PNG
// without a display session: dictaflow-snapshot <output-dir>

let output = CommandLine.arguments.count > 1
    ? URL(fileURLWithPath: CommandLine.arguments[1])
    : URL(fileURLWithPath: "build/snapshots")
try? FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

let appearance = NSApplication.shared
appearance.setActivationPolicy(.prohibited)

@MainActor
func render(_ state: AppModel.PreviewState, _ name: String, scheme: ColorScheme) {
    let model = AppModel(preview: state)
    let view = ContentView()
        .environmentObject(model)
        .environment(\.colorScheme, scheme)
        .environment(\.snapshotMode, true)
        .frame(width: 1080, height: 680)

    let renderer = ImageRenderer(content: view)
    renderer.scale = 2
    renderer.proposedSize = ProposedViewSize(width: 1080, height: 680)
    guard let image = renderer.cgImage else {
        print("render failed: \(name)")
        return
    }
    let rep = NSBitmapImageRep(cgImage: image)
    guard let data = rep.representation(using: .png, properties: [:]) else {
        print("encode failed: \(name)")
        return
    }
    let url = output.appendingPathComponent("\(name).png")
    try? data.write(to: url)
    print(url.path)
}

@MainActor
func renderSettings(_ name: String, scheme: ColorScheme) {
    let model = AppModel(preview: .ready)
    let view = PushToTalkSettings()
        .environmentObject(model)
        .environment(\.colorScheme, scheme)
        .environment(\.snapshotMode, true)
        .background(scheme == .dark ? Color(nsColor: .windowBackgroundColor) : Color(nsColor: .controlBackgroundColor))
    let renderer = ImageRenderer(content: view)
    renderer.scale = 2
    guard let image = renderer.cgImage else { return }
    let rep = NSBitmapImageRep(cgImage: image)
    guard let data = rep.representation(using: .png, properties: [:]) else { return }
    try? data.write(to: output.appendingPathComponent("\(name).png"))
    print(output.appendingPathComponent("\(name).png").path)
}

MainActor.assumeIsolated {
    render(.ready, "01-ready", scheme: .light)
    render(.done, "02-done", scheme: .light)
    render(.recording, "03-recording", scheme: .light)
    render(.live, "03b-live", scheme: .light)
    render(.transcribing, "04-transcribing", scheme: .light)
    render(.nomodel, "05-nomodel", scheme: .light)
    render(.downloading, "06-downloading", scheme: .light)
    render(.preparing, "07-preparing", scheme: .light)
    render(.done, "08-done-dark", scheme: .dark)
    render(.nomodel, "09-nomodel-dark", scheme: .dark)
    renderSettings("10-ptt-settings", scheme: .light)
    renderSettings("11-ptt-settings-dark", scheme: .dark)
}
