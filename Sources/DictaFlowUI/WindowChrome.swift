import AppKit
import SwiftUI
import DictaFlowKit

/// Puts the window buttons on the same line as the brand.
///
/// A hidden-titlebar window keeps its three buttons where a 32 pt title bar would
/// have them: x = 9, centred 16 pt from the top. Our header is taller, so the brand
/// sat 10 pt lower than the buttons and looked detached. The buttons are moved to
/// the header's centre line and a comfortable inset instead; AppKit lays them out
/// again on resize, full screen and key changes, so the move is re-applied then.
public enum WindowChrome {
    /// Height of the header row, sidebar and main column alike.
    public static let headerHeight: CGFloat = 48
    /// Leading inset of the first window button.
    public static let lightsInset: CGFloat = 20
    /// Distance between the buttons' origins (Tahoe spaces them 23 pt apart).
    public static let lightsSpacing: CGFloat = 23
    public static let lightSize: CGFloat = 14
    /// Where the brand starts: after the third button, with the same gap as the inset.
    public static var brandInset: CGFloat {
        lightsInset + lightsSpacing * 2 + lightSize + 16
    }

    private static var observed = Set<ObjectIdentifier>()

    @MainActor
    public static func attach(to window: NSWindow) {
        apply(to: window)
        let id = ObjectIdentifier(window)
        guard !observed.contains(id) else { return }
        observed.insert(id)
        let names: [Notification.Name] = [
            NSWindow.didResizeNotification,
            NSWindow.didEndLiveResizeNotification,
            NSWindow.didExitFullScreenNotification,
            NSWindow.didBecomeKeyNotification,
            NSWindow.didResignKeyNotification,
            NSWindow.didChangeScreenNotification,
        ]
        for name in names {
            NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak window] _ in
                MainActor.assumeIsolated {
                    guard let window else { return }
                    apply(to: window)
                    // AppKit sometimes lays the titlebar out once more after the
                    // notification; a second pass on the next turn catches that.
                    DispatchQueue.main.async { apply(to: window) }
                }
            }
        }
        NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: window, queue: .main
        ) { _ in
            MainActor.assumeIsolated { _ = observed.remove(id) }
        }
    }

    @MainActor
    public static func apply(to window: NSWindow) {
        // In full screen the buttons live in the menu-bar reveal; leave them alone.
        guard !window.styleMask.contains(.fullScreen) else { return }
        let buttons = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
            .compactMap { window.standardWindowButton($0) }
        guard buttons.count == 3, let bar = buttons[0].superview else { return }

        // Centre line of our header, expressed in the titlebar view's coordinates.
        // The titlebar view is a strip at the top of the window, origin bottom-left.
        let barTopInWindow = bar.convert(NSPoint(x: 0, y: bar.bounds.maxY), to: nil).y
        let windowTop = window.contentView?.frame.maxY ?? window.frame.height
        let offsetFromTop = windowTop - barTopInWindow
        let centreFromBarTop = headerHeight / 2 - offsetFromTop
        let y = (bar.isFlipped
                 ? centreFromBarTop - lightSize / 2
                 : bar.bounds.maxY - centreFromBarTop - lightSize / 2).rounded()

        for (index, button) in buttons.enumerated() {
            let origin = NSPoint(x: lightsInset + CGFloat(index) * lightsSpacing, y: y)
            if button.frame.origin != origin { button.setFrameOrigin(origin) }
        }
    }

    /// In capture mode nothing is drawn by the window server, so the buttons are
    /// invisible in the image. This returns their real frames instead.
    @MainActor
    public static func buttonRects(in view: NSView?) -> [CGRect] {
        guard let view, let window = view.window else { return [] }
        return [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
            .compactMap { window.standardWindowButton($0) }
            .map { $0.convert($0.bounds, to: view) }
    }
}

/// Hands the hosting NSWindow to SwiftUI code — `NSApp.windows.first` is not
/// necessarily ours once the HUD panel or the settings window exist.
struct WindowReader: NSViewRepresentable {
    let onWindow: (NSWindow) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = ReaderView()
        view.onWindow = onWindow
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    final class ReaderView: NSView {
        var onWindow: ((NSWindow) -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            DispatchQueue.main.async { [weak self] in
                guard self != nil else { return }
                self?.onWindow?(window)
            }
        }
    }
}

/// Snapshot stand-in for the window buttons, which the renderer cannot draw.
struct FakeLights: View {
    var body: some View {
        HStack(spacing: WindowChrome.lightsSpacing - WindowChrome.lightSize) {
            Circle().fill(Color(hex: 0xFF5F57))
            Circle().fill(Color(hex: 0xFEBC2E))
            Circle().fill(Color(hex: 0x28C840))
        }
        .frame(height: WindowChrome.lightSize)
        .fixedSize()
    }
}
