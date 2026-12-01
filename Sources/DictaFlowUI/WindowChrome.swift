import AppKit
import SwiftUI
import DictaFlowKit

/// Where the window buttons sit and where the brand starts.
///
/// A hidden-titlebar window still gets its three system buttons at x=9/32/55, which
/// blocks the left corner. Moving them is the only way to put the mark truly at the
/// edge — the experiment switch lets us render and compare the variants.
public enum WindowChrome {
    public enum Lights: String { case left, mid, right }

    public static var lights: Lights {
        Lights(rawValue: ProcessInfo.processInfo.environment["DF_LIGHTS"] ?? "") ?? .left
    }

    /// Leading inset for the brand, in points.
    public static var brandInset: CGFloat {
        if let raw = ProcessInfo.processInfo.environment["DF_BRAND"], let value = Double(raw) {
            return CGFloat(value)
        }
        return lights == .left ? 76 : 16
    }

    /// Stacked header: window buttons keep their native corner, the brand moves to
    /// the left edge of a taller bar. The buttons stay where the system expects them.
    public static var stacked: Bool {
        (ProcessInfo.processInfo.environment["DF_STACKED"] ?? "") == "1"
    }

    public static var titlebarHeight: CGFloat { stacked ? 82 : 52 }

    /// Own window buttons on the right, system buttons hidden: the only way to have
    /// the brand at the very corner in a 52 pt bar.
    public static var ownButtons: Bool {
        (ProcessInfo.processInfo.environment["DF_OWN_BUTTONS"] ?? "") == "1"
    }

    public static func apply(to window: NSWindow?) {
        guard let window else { return }
        let buttons = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
            .compactMap { window.standardWindowButton($0) }
        guard buttons.count == 3 else { return }

        if ownButtons {
            buttons.forEach { $0.isHidden = true }
            AppLog.write("chrome: own buttons, brand \(brandInset)")
            return
        }

        let startX: CGFloat
        switch lights {
        case .left:  startX = 9
        case .mid:   startX = 190
        case .right: startX = max(120, window.frame.width - 96)
        }

        for (index, button) in buttons.enumerated() {
            var frame = button.frame
            frame.origin.x = startX + CGFloat(index) * 23
            button.frame = frame
        }
        AppLog.write("chrome: lights \(lights.rawValue) at \(startX), brand \(brandInset)")
    }

    /// In capture mode nothing is drawn by the window server, so the buttons are
    /// invisible in the image. This draws their real frames instead.
    public static func buttonRects(in view: NSView?) -> [CGRect] {
        guard let view, let window = view.window else { return [] }
        return [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
            .compactMap { window.standardWindowButton($0) }
            .map { $0.convert($0.bounds, to: view) }
    }
}
