import SwiftUI
import AppKit
import DictaFlowKit

/// A small floating card that shows what is being heard while the push-to-talk key is
/// held in another app. It is a non-activating panel: it never takes focus away from
/// the text field the words are going into.
@MainActor
public final class DictationHUD {
    private var panel: NSPanel?

    public init() {}

    public func show(model: AppModel) {
        if panel == nil {
            let size = NSSize(width: 400, height: 104)
            let panel = NSPanel(
                contentRect: NSRect(origin: .zero, size: size),
                styleMask: [.borderless, .nonactivatingPanel],
                backing: .buffered,
                defer: false
            )
            panel.isOpaque = false
            panel.backgroundColor = .clear
            panel.hasShadow = false
            panel.level = .statusBar
            panel.ignoresMouseEvents = true
            panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
            panel.hidesOnDeactivate = false
            panel.contentView = NSHostingView(
                rootView: HUDView().environmentObject(model)
            )
            self.panel = panel
        }
        position()
        panel?.orderFrontRegardless()
    }

    public func hide() {
        panel?.orderOut(nil)
    }

    private func position() {
        let pointer = NSEvent.mouseLocation
        guard let panel, let screen = NSScreen.screens.first(where: { $0.frame.contains(pointer) }) ?? NSScreen.main else {
            return
        }
        let frame = screen.visibleFrame
        panel.setFrameOrigin(
            NSPoint(
                x: frame.midX - panel.frame.width / 2,
                y: frame.minY + 96
            )
        )
    }
}

struct HUDView: View {
    @EnvironmentObject private var model: AppModel
    @State private var pulse = false

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            ZStack {
                Circle()
                    .fill(T.ember.opacity(0.18))
                    .frame(width: 26, height: 26)
                    .scaleEffect(pulse ? 1.15 : 0.9)
                    .opacity(pulse ? 0.5 : 1)
                Circle()
                    .fill(model.isTranscribing ? T.amber : T.ember)
                    .frame(width: 10, height: 10)
            }
            .onAppear {
                withAnimation(.easeInOut(duration: 0.7).repeatForever(autoreverses: true)) {
                    pulse = true
                }
            }

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(model.isTranscribing ? "Wird eingefügt …" : "Hört zu — loslassen zum Einfügen")
                    if let target = model.pttTarget {
                        Text("→")
                            .foregroundStyle(.white.opacity(0.3))
                        Text(target)
                            .foregroundStyle(.white.opacity(0.8))
                    }
                }
                .font(FontBook.sans(11, .semibold))
                .foregroundStyle(.white.opacity(0.55))
                .lineLimit(1)

                Text(model.transcript.isEmpty ? "Sprich einfach los." : model.transcript)
                    .font(FontBook.sans(14))
                    .foregroundStyle(.white.opacity(model.transcript.isEmpty ? 0.45 : 0.95))
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(width: 400, height: 104)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color(hex: 0x15171E).opacity(0.97))
                .shadow(color: .black.opacity(0.35), radius: 18, y: 8)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.white.opacity(0.08), lineWidth: 1)
        )
    }
}
