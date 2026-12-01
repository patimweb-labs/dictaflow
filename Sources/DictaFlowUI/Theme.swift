import SwiftUI
import AppKit
import DictaFlowKit

/// Design tokens, taken one-to-one from design/index.html.
public enum T {
    private static func hex(_ value: UInt32) -> NSColor {
        NSColor(
            srgbRed: CGFloat((value >> 16) & 0xFF) / 255,
            green: CGFloat((value >> 8) & 0xFF) / 255,
            blue: CGFloat(value & 0xFF) / 255,
            alpha: 1
        )
    }

    private static func rgba(_ value: UInt32, _ alpha: CGFloat) -> NSColor {
        hex(value).withAlphaComponent(alpha)
    }

    private static func dual(_ light: NSColor, _ dark: NSColor) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light
        })
    }

    // Surfaces
    public static let page = dual(hex(0xF3F1EC), hex(0x07080B))
    public static let win = dual(hex(0xFBFAF7), hex(0x0E1015))
    public static let side = dual(hex(0xF1EEE8), hex(0x0B0C10))
    public static let surface = dual(hex(0xFFFFFF), hex(0x14161D))
    public static let surface2 = dual(hex(0xF6F3EE), hex(0x181B23))

    // Lines
    public static let line = dual(rgba(0x14121E, 0.09), rgba(0xFFFFFF, 0.07))
    public static let lineStrong = dual(rgba(0x14121E, 0.16), rgba(0xFFFFFF, 0.13))

    // Ink
    public static let ink = dual(hex(0x16151B), hex(0xF1EFF6))
    public static let ink2 = dual(hex(0x5E5B66), hex(0xA3A0AE))
    public static let ink3 = dual(hex(0x94909C), hex(0x6B6876))

    // Accents
    public static let ember = Color(hex: 0xFF5B2E)
    public static let ember2 = Color(hex: 0xFF8A3D)
    public static let emberDeep = Color(hex: 0xE03A12)
    public static let emberSoft = dual(rgba(0xFF5B2E, 0.12), rgba(0xFF5B2E, 0.16))
    public static let emberGlow = Color(hex: 0xFF5B2E).opacity(0.35)
    public static let signal = dual(hex(0x14B87A), hex(0x3DDC97))
    public static let signalSoft = dual(rgba(0x14B87A, 0.14), rgba(0x3DDC97, 0.14))
    public static let amber = Color(hex: 0xE8A21A)
    public static let barIdle = dual(rgba(0x14121E, 0.14), rgba(0xFFFFFF, 0.12))

    // Metrics
    public static let windowRadius: CGFloat = 14
    public static let titlebarHeight: CGFloat = 52
    public static let sidebarWidth: CGFloat = 264
    public static let paperRadius: CGFloat = 14
}

extension Color {
    init(hex value: UInt32) {
        self.init(
            .sRGB,
            red: Double((value >> 16) & 0xFF) / 255,
            green: Double((value >> 8) & 0xFF) / 255,
            blue: Double(value & 0xFF) / 255,
            opacity: 1
        )
    }
}

/// The three families the design asks for, loaded from the bundle with a
/// graceful fall back to the system faces if registration fails.
public enum FontBook {
    public static func register() {
        var registered: [String] = []
        for name in ["InterTight", "InstrumentSerif-Regular", "InstrumentSerif-Italic", "JetBrainsMono"] {
            guard let url = Bundle.module.url(forResource: name, withExtension: "ttf", subdirectory: "Fonts")
                ?? Bundle.module.url(forResource: name, withExtension: "ttf") else { continue }
            if CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil) {
                registered.append(name)
            }
        }
        AppLog.write("fonts: registered \(registered.joined(separator: ", "))")
    }

    private static var available: Set<String> = []

    private static func has(_ name: String) -> Bool {
        if available.isEmpty {
            var names: Set<String> = []
            for family in NSFontManager.shared.availableFontFamilies {
                for member in NSFontManager.shared.availableMembers(ofFontFamily: family) ?? [] {
                    if let postScript = member.first as? String { names.insert(postScript) }
                }
            }
            available = names
        }
        return available.contains(name)
    }

    public static func sans(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
        let face: String
        switch weight {
        case .bold, .heavy, .black: face = "InterTight-Regular_Bold"
        case .semibold: face = "InterTight-Regular_SemiBold"
        case .medium: face = "InterTight-Regular_Medium"
        default: face = "InterTight-Regular"
        }
        return has(face) ? .custom(face, size: size) : .system(size: size, weight: weight)
    }

    /// One family for the whole app. The design mixed three (Inter Tight, Instrument
    /// Serif, JetBrains Mono); this switch collapses all three onto Inter Tight.
    /// Flip these two functions back to the other faces to restore the mixed typography.
    public static func serif(_ size: CGFloat, italic: Bool = false) -> Font {
        sans(size)
    }

    public static func mono(_ size: CGFloat, medium: Bool = false) -> Font {
        sans(size, medium ? .medium : .regular)
    }
}


/// Set by the snapshot tool: renderers cannot draw ScrollView or popover content,
/// so those are swapped for plain stacks while a preview PNG is produced.
public struct SnapshotModeKey: EnvironmentKey {
    public static let defaultValue = false
}

extension EnvironmentValues {
    public var snapshotMode: Bool {
        get { self[SnapshotModeKey.self] }
        set { self[SnapshotModeKey.self] = newValue }
    }
}
