import SwiftUI

// MARK: - Cursor

extension View {
    /// Hand cursor over anything clickable — the mockup's `cursor: pointer`.
    /// `pointerStyle` binds the cursor to the view's region, so it cannot leak
    /// the way a manually pushed NSCursor can.
    public func linkCursor() -> some View {
        pointerStyle(.link)
    }
}

// MARK: - Small pieces from the design system

public struct Chip<Content: View>: View {
    private let content: Content

    public init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    public var body: some View {
        HStack(spacing: 6) { content }
            .font(FontBook.sans(12))
            .foregroundStyle(T.ink2)
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(Capsule().fill(T.surface2))
            .overlay(Capsule().strokeBorder(T.line, lineWidth: 1))
    }
}

public struct Kbd: View {
    let text: String

    public init(_ text: String) {
        self.text = text
    }

    public var body: some View {
        Text(text)
            .font(FontBook.mono(11))
            .foregroundStyle(T.ink2)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(
                RoundedRectangle(cornerRadius: 5)
                    .fill(T.surface2)
                    .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(T.line, lineWidth: 1))
            )
    }
}

public struct TitlePill: View {
    let dot: Color?
    let icon: String?
    let text: String

    public init(dot: Color? = nil, icon: String? = nil, text: String) {
        self.dot = dot
        self.icon = icon
        self.text = text
    }

    public var body: some View {
        HStack(spacing: 7) {
            if let dot {
                Circle().fill(dot).frame(width: 7, height: 7)
                    .shadow(color: dot.opacity(0.45), radius: 3)
            }
            if let icon {
                Image(systemName: icon).font(.system(size: 11, weight: .semibold))
            }
            Text(text).font(FontBook.sans(12, .medium)).foregroundStyle(T.ink2)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Capsule().fill(T.surface))
        .overlay(Capsule().strokeBorder(T.line, lineWidth: 1))
        .fixedSize()
    }
}

/// The DictaFlow mark: the app icon itself, so the window shows exactly what the Dock
/// shows. The earlier luminance-cut mark washed out on the light header.
public struct BrandMark: View {
    private static let icon: NSImage? = {
        guard let url = Bundle.module.url(forResource: "appicon", withExtension: "png", subdirectory: "Brand")
                ?? Bundle.module.url(forResource: "appicon", withExtension: "png") else { return nil }
        return NSImage(contentsOf: url)
    }()

    private let size: CGFloat

    public init(size: CGFloat = 26) {
        self.size = size
    }

    public var body: some View {
        Group {
            if let image = Self.icon {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.high)
                    .antialiased(true)
                    .scaledToFit()
            } else {
                LogoMark()
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

public struct LogoMark: View {
    public init() {}

    public var body: some View {
        RoundedRectangle(cornerRadius: 6.5)
            .fill(LinearGradient(colors: [T.ember2, T.emberDeep], startPoint: .topLeading, endPoint: .bottomTrailing))
            .frame(width: 22, height: 22)
            .overlay(
                HStack(spacing: 1.6) {
                    ForEach(Array([4.0, 7.0, 12.0, 8.0, 4.5, 4.0, 1.2].enumerated()), id: \.offset) { _, height in
                        Capsule().fill(.white)
                            .frame(width: 1.6, height: height)
                    }
                }
            )
    }
}

// MARK: - Record button

public struct RecordButton: View {
    let isRecording: Bool
    let enabled: Bool
    let level: Float
    let action: () -> Void

    @State private var ping = false

    public init(isRecording: Bool, enabled: Bool, level: Float, action: @escaping () -> Void) {
        self.isRecording = isRecording
        self.enabled = enabled
        self.level = level
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            ZStack {
                if isRecording {
                    Circle()
                        .strokeBorder(T.ember, lineWidth: 1.5)
                        .scaleEffect(1.10 + CGFloat(level) * 0.45)
                        .opacity(0.18 + Double(level) * 0.7)
                    Circle()
                        .strokeBorder(T.ember, lineWidth: 1.5)
                        .scaleEffect(1.3 + CGFloat(level) * 0.7)
                        .opacity(Double(level) * 0.4)
                    Circle()
                        .strokeBorder(T.ember, lineWidth: 1.5)
                        .scaleEffect(ping ? 1.9 : 1.0)
                        .opacity(ping ? 0 : 0.5)
                        .animation(
                            .easeOut(duration: 1.6).repeatForever(autoreverses: false),
                            value: ping
                        )
                }

                Circle()
                    .fill(
                        RadialGradient(
                            colors: [T.ember2, T.ember, T.emberDeep],
                            center: UnitPoint(x: 0.35, y: 0.30),
                            startRadius: 2,
                            endRadius: 80
                        )
                    )
                    .frame(width: 96, height: 96)
                    .shadow(color: T.ember.opacity(0.35), radius: 22, y: 12)
                    .overlay(
                        Circle().strokeBorder(
                            LinearGradient(
                                colors: [.white.opacity(0.35), .clear],
                                startPoint: .top, endPoint: .bottom
                            ),
                            lineWidth: 1
                        )
                    )
                    .overlay(
                        Circle().strokeBorder(
                            LinearGradient(colors: [.clear, .black.opacity(0.25)], startPoint: .center, endPoint: .bottom),
                            lineWidth: 6
                        )
                        .blur(radius: 4)
                        .offset(y: -1)
                    )

                if isRecording {
                    RoundedRectangle(cornerRadius: 3.2)
                        .fill(.white)
                        .frame(width: 14, height: 14)
                } else {
                    Image(systemName: "mic.fill")
                        .font(.system(size: 28, weight: .regular))
                        .foregroundStyle(.white)
                }
            }
            .frame(width: 96, height: 96)
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .linkCursor()
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.45)
        .grayscale(enabled ? 0 : 1)
        .onAppear { ping = true }
        .onChange(of: isRecording) { _, recording in
            ping = false
            if recording {
                DispatchQueue.main.async { ping = true }
            }
        }
    }
}

// MARK: - Waveform

public struct Waveform: View {
    let levels: [Float]
    let state: ScreenState

    public init(levels: [Float], state: ScreenState) {
        self.levels = levels
        self.state = state
    }

    public var body: some View {
        GeometryReader { geometry in
            let count = max(levels.count, 1)
            let spacing: CGFloat = 3
            let barWidth = max(2, (geometry.size.width - spacing * CGFloat(count - 1)) / CGFloat(count))
            HStack(alignment: .center, spacing: spacing) {
                ForEach(0..<count, id: \.self) { index in
                    let level = index < levels.count ? levels[index] : 0
                    Capsule()
                        .fill(fill(for: level))
                        .frame(width: barWidth, height: barHeight(level))
                }
            }
            .frame(width: geometry.size.width, height: 54, alignment: .center)
        }
        .frame(height: 54)
        .animation(.easeOut(duration: 0.09), value: levels)
    }

    /// Slightly compressed at the bottom, restrained at the top: normal speech
    /// lives between a third and two thirds of the meter, peaks get the rest.
    private func barHeight(_ level: Float) -> CGFloat {
        guard level > 0.02 else { return 4 }
        let shaped = pow(Double(min(1, level)), 1.15)
        return max(4, min(54, CGFloat(shaped) * 54))
    }

    private func fill(for level: Float) -> AnyShapeStyle {
        switch state {
        case .recording where level > 0.04:
            return AnyShapeStyle(LinearGradient(colors: [T.ember2, T.ember], startPoint: .top, endPoint: .bottom))
        case .done, .transcribing:
            return AnyShapeStyle(T.ink3.opacity(0.5))
        default:
            return AnyShapeStyle(T.barIdle)
        }
    }
}

public struct Sparkline: View {
    let values: [Float]

    public init(values: [Float]) {
        self.values = values
    }

    public var body: some View {
        HStack(alignment: .center, spacing: 1) {
            ForEach(Array(values.prefix(12).enumerated()), id: \.offset) { _, value in
                Capsule()
                    .fill(T.ink3.opacity(0.6))
                    .frame(width: 2, height: 2 + CGFloat(max(0, min(1, value))) * 8)
            }
        }
        .frame(height: 10)
    }
}

public struct StatChip: View {
    let text: String
    let hot: Bool

    public init(_ text: String, hot: Bool = false) {
        self.text = text
        self.hot = hot
    }

    public var body: some View {
        Text(text)
            .font(FontBook.mono(11))
            .foregroundStyle(hot ? T.signal : T.ink2)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(hot ? T.signalSoft : T.surface2)
            )
    }
}

// MARK: - Onboarding orb

public struct Orb: View {
    public init() {}

    public var body: some View {
        ZStack {
            Circle().strokeBorder(T.lineStrong, lineWidth: 1).frame(width: 116, height: 116)
            Circle().strokeBorder(T.line, lineWidth: 1).frame(width: 88, height: 88)
            Circle()
                .fill(
                    RadialGradient(
                        colors: [T.ember2, T.ember, Color(hex: 0xC92E0B)],
                        center: UnitPoint(x: 0.42, y: 0.36),
                        startRadius: 1,
                        endRadius: 38
                    )
                )
                .frame(width: 60, height: 60)
            HStack(alignment: .center, spacing: 3) {
                Capsule().fill(.white).frame(width: 2.2, height: 2)
                Capsule().fill(.white).frame(width: 2.4, height: 12)
                Capsule().fill(.white).frame(width: 2.4, height: 22)
                Capsule().fill(.white).frame(width: 2.4, height: 16)
                Capsule().fill(.white).frame(width: 2.4, height: 8)
                Capsule().fill(.white).frame(width: 2, height: 2)
            }
        }
        .frame(width: 120, height: 120)
    }
}

public struct ShimmerBar: View {
    let widthFraction: CGFloat
    @State private var phase: CGFloat = -1.2

    public init(widthFraction: CGFloat) {
        self.widthFraction = widthFraction
    }

    public var body: some View {
        GeometryReader { geometry in
            RoundedRectangle(cornerRadius: 6)
                .fill(T.surface2)
                .frame(width: geometry.size.width * widthFraction)
                .overlay(alignment: .leading) {
                    LinearGradient(
                        colors: [.clear, T.emberSoft, .clear],
                        startPoint: .leading, endPoint: .trailing
                    )
                    .frame(width: geometry.size.width * 0.5)
                    .offset(x: phase * geometry.size.width)
                }
                .clipShape(RoundedRectangle(cornerRadius: 6))
        }
        .frame(height: 18)
        .onAppear {
            withAnimation(.linear(duration: 1.4).repeatForever(autoreverses: false)) {
                phase = 1.6
            }
        }
    }
}

public struct Spinner: View {
    @State private var spin = false

    public init() {}

    public var body: some View {
        Circle()
            .trim(from: 0, to: 0.75)
            .stroke(T.ember, style: StrokeStyle(lineWidth: 2, lineCap: .round))
            .frame(width: 12, height: 12)
            .rotationEffect(.degrees(spin ? 360 : 0))
            .onAppear {
                withAnimation(.linear(duration: 0.8).repeatForever(autoreverses: false)) { spin = true }
            }
    }
}

// MARK: - Button styles

public struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    var big = false

    public init(big: Bool = false) {
        self.big = big
    }

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(FontBook.sans(big ? 14 : 13, .medium))
            .foregroundStyle(T.win)
            .padding(.horizontal, big ? 20 : 13)
            .padding(.vertical, big ? 12 : 8)
            .background(RoundedRectangle(cornerRadius: big ? 11 : 9).fill(T.ink))
            .opacity(!enabled ? 0.4 : (configuration.isPressed ? 0.8 : 1))
            .linkCursor()
    }
}

public struct GhostButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    var small = false

    public init(small: Bool = false) {
        self.small = small
    }

    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(FontBook.sans(small ? 12 : 13, .medium))
            .foregroundStyle(T.ink)
            .padding(.horizontal, small ? 10 : 13)
            .padding(.vertical, small ? 5 : 8)
            .background(
                RoundedRectangle(cornerRadius: small ? 7 : 9)
                    .fill(configuration.isPressed ? T.surface2 : T.surface)
            )
            .overlay(RoundedRectangle(cornerRadius: small ? 7 : 9).strokeBorder(T.lineStrong, lineWidth: 1))
            .opacity(enabled ? 1 : 0.4)
            .contentShape(RoundedRectangle(cornerRadius: small ? 7 : 9))
            .linkCursor()
    }
}

public struct Badge: View {
    let text: String
    let color: Color
    let fill: Color

    public init(_ text: String, color: Color, fill: Color) {
        self.text = text
        self.color = color
        self.fill = fill
    }

    public var body: some View {
        Text(text)
            .font(FontBook.sans(10, .semibold))
            .foregroundStyle(color)
            .padding(.horizontal, 6)
            .padding(.vertical, 1.5)
            .background(Capsule().fill(fill))
            .fixedSize()
    }
}

public struct ProgressBar: View {
    let fraction: Double
    var height: CGFloat = 4

    public init(fraction: Double, height: CGFloat = 4) {
        self.fraction = fraction
        self.height = height
    }

    public var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                Capsule().fill(T.surface2)
                    .overlay(Capsule().strokeBorder(T.line, lineWidth: 1))
                Capsule()
                    .fill(LinearGradient(colors: [T.ember2, T.ember], startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(height, min(1, max(0, fraction)) * geometry.size.width))
            }
        }
        .frame(height: height)
        .animation(.easeOut(duration: 0.25), value: fraction)
        .accessibilityValue("\(Int(fraction * 100)) Prozent")
    }
}
