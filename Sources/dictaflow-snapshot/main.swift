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
        .frame(width: 1080, height: 700)

    let renderer = ImageRenderer(content: view)
    renderer.scale = 2
    renderer.proposedSize = ProposedViewSize(width: 1080, height: 700)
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
func renderPart<V: View>(_ content: V, _ name: String, scheme: ColorScheme, state: AppModel.PreviewState = .ready) {
    let model = AppModel(preview: state)
    let view = content
        .environmentObject(model)
        .environment(\.colorScheme, scheme)
        .environment(\.snapshotMode, true)
        .background(scheme == .dark ? Color(hex: 0x14161D) : Color.white)
    let renderer = ImageRenderer(content: view)
    renderer.scale = 2
    guard let image = renderer.cgImage else { return }
    let rep = NSBitmapImageRep(cgImage: image)
    guard let data = rep.representation(using: .png, properties: [:]) else { return }
    try? data.write(to: output.appendingPathComponent("\(name).png"))
    print(output.appendingPathComponent("\(name).png").path)
}

extension Color {
    init(hex value: UInt32) {
        self.init(.sRGB, red: Double((value >> 16) & 0xFF) / 255,
                  green: Double((value >> 8) & 0xFF) / 255,
                  blue: Double(value & 0xFF) / 255, opacity: 1)
    }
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
    render(.failed, "12-failed", scheme: .light)
    renderPart(ModelPicker {}, "13-model-picker", scheme: .light)
    renderPart(ModelPicker {}, "14-model-picker-dark", scheme: .dark, state: .downloading)
}
