import SwiftUI
import AppKit
import Combine
import DictaFlowKit

public struct ContentView: View {
    @EnvironmentObject private var model: AppModel
    @State private var selectedHistory: UUID?

    public init() {}

    public var body: some View {
        VStack(spacing: 0) {
            TitleBar()
            HStack(spacing: 0) {
                Sidebar(selectedHistory: $selectedHistory)
                MainPanel()
            }
        }
        .background(T.win)
        .frame(minWidth: 960, minHeight: 620)
        .background(
            GeometryReader { proxy in
                Color.clear.onAppear {
                    let window = NSApp.windows.first
                    let buttons = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
                        .compactMap { window?.standardWindowButton($0) }
                        .map { NSStringFromRect($0.convert($0.bounds, to: nil)) }
                    AppLog.write(String(
                        format: "layout: root y=%.1f h=%.1f, window h=%.1f, contentLayout=%@, buttons=[%@]",
                        proxy.frame(in: .global).minY,
                        proxy.frame(in: .global).height,
                        window?.frame.height ?? 0,
                        NSStringFromRect(window?.contentLayoutRect ?? .zero),
                        buttons.joined(separator: " ")
                    ))
                }
            }
        )
        .onDrop(of: [.fileURL], isTargeted: $model.isDragTarget) { providers in
            guard let provider = providers.first else { return false }
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                guard let url else { return }
                Task { @MainActor in await model.transcribeFile(url) }
            }
            return true
        }
        .focusable()
        .focusEffectDisabled()
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            // The user may have granted Accessibility while we were in the background.
            model.applyPushToTalk()
        }
        .onAppear { WindowChrome.apply(to: NSApp.windows.first) }
        .onKeyPress(.space) {
            guard model.screen == .ready || model.screen == .recording else { return .ignored }
            guard !model.isEditing else { return .ignored }
            Task { await model.toggleRecording() }
            return .handled
        }
    }
}

// MARK: - Title bar

struct TitleBar: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        Group {
            if WindowChrome.stacked {
                // Taller bar: the window buttons keep the corner, the brand sits below.
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 14) {
                        Spacer()
                        PushToTalkPill()
                        TitlePill(icon: "lock.fill", text: "Offline")
                        enginePill
                    }
                    .frame(height: 30)

                    HStack(spacing: 9) {
                        BrandMark(size: 26)
                        Text("DictaFlow")
                            .font(FontBook.sans(14, .semibold))
                            .foregroundStyle(T.ink)
                        Spacer()
                    }
                    .padding(.bottom, 10)
                }
                .padding(.horizontal, 16)
            } else {
                HStack(spacing: 14) {
                    HStack(spacing: 9) {
                        BrandMark(size: 26)
                        Text("DictaFlow")
                            .font(FontBook.sans(14, .semibold))
                            .foregroundStyle(T.ink)
                    }
                    // Measured: the system buttons sit at x=9/32/55 and end at 69 pt.
                    .padding(.leading, WindowChrome.ownButtons
                             ? 0
                             : max(0, WindowChrome.brandInset - 16))
                    Spacer()
                    PushToTalkPill()
                    TitlePill(icon: "lock.fill", text: "Offline")
                    enginePill
                    if WindowChrome.ownButtons { WindowButtons() }
                }
                .padding(.horizontal, 16)
            }
        }
        .frame(height: WindowChrome.titlebarHeight)
        .background(T.side)
        .overlay(alignment: .bottom) {
            Rectangle().fill(T.line).frame(height: 1)
        }
        // Real geometry of the running window, not of a rendered snapshot: the capture
        // instance draws itself and does not necessarily share the window's inset.
        .background(
            GeometryReader { proxy in
                Color.clear.onAppear {
                    let bar = proxy.frame(in: .global)
                    let window = NSApp.windows.first(where: { $0.isVisible })
                    AppLog.write(String(
                        format: "header: bar y=%.1f h=%.1f, window h=%.1f, contentLayout=%@",
                        bar.minY, bar.height,
                        window?.frame.height ?? 0,
                        NSStringFromRect(window?.contentLayoutRect ?? .zero)
                    ))
                }
            }
        )
    }

    private var enginePill: some View {
        TitlePill(dot: dotColor, text: engineText)
    }

    private var engineText: String {
        switch model.screen {
        case .nomodel: return "Kein Modell"
        case .preparing: return "Kompiliert … \(model.loadElapsed)s"
        case .recording: return "Hört zu"
        case .transcribing: return "Dekodiert …"
        default: return "Phonon-2.5 · Neural Engine"
        }
    }

    private var dotColor: Color {
        switch model.screen {
        case .nomodel: return T.ink3
        case .preparing: return T.amber
        case .recording: return T.ember
        case .transcribing: return T.amber
        default: return T.signal
        }
    }
}

// MARK: - Sidebar

struct Sidebar: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.snapshotMode) private var snapshotMode
    @Binding var selectedHistory: UUID?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("VERLAUF")
                    .font(FontBook.sans(11, .semibold))
                    .tracking(0.9)
                    .foregroundStyle(T.ink3)
                Spacer()
                Text("\(model.history.count)")
                    .font(FontBook.sans(11, .semibold))
                    .foregroundStyle(T.ink3)
            }
            .padding(.horizontal, 18)
            .padding(.top, 18)
            .padding(.bottom, 8)
            .contentShape(Rectangle())
            .contextMenu {
                Button(role: .destructive) { model.clearHistory() } label: {
                    Label("Verlauf leeren", systemImage: "trash")
                }
                .disabled(model.history.isEmpty)
            }

            if snapshotMode {
                historyList.frame(maxHeight: .infinity, alignment: .top)
            } else {
                ScrollView { historyList }.frame(maxHeight: .infinity)
            }

            ModelCard()
        }
        .frame(width: T.sidebarWidth)
        .frame(maxHeight: .infinity)
        .background(T.side)
        .overlay(alignment: .trailing) {
            Rectangle().fill(T.line).frame(width: 1)
        }
    }

    private func isActive(_ item: AppModel.HistoryItem) -> Bool {
        if let selectedHistory { return selectedHistory == item.id }
        return model.screen == .done && model.history.first?.id == item.id
    }

    private var historyList: some View {
        VStack(spacing: 2) {
            ForEach(model.history) { item in
                HistoryRow(item: item, active: isActive(item)) {
                    selectedHistory = item.id
                    model.selectHistory(item)
                } onDelete: {
                    if selectedHistory == item.id { selectedHistory = nil }
                    model.removeHistory(item.id)
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
    }
}

struct HistoryRow: View {
    let item: AppModel.HistoryItem
    let active: Bool
    let action: () -> Void
    let onDelete: () -> Void

    @State private var hover = false
    @State private var trashHover = false

    var body: some View {
        ZStack(alignment: .topTrailing) {
            selectionButton
            if hover {
                Button(action: onDelete) {
                    Image(systemName: "trash")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(trashHover ? T.ember : T.ink2)
                        .frame(width: 20, height: 20)
                        .background(Circle().fill(T.surface2))
                        .overlay(Circle().strokeBorder(trashHover ? T.emberSoft : T.line, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .linkCursor()
                .onHover { trashHover = $0 }
                .padding(5)
                .transition(.opacity)
            }
        }
        .onHover { hover = $0 }
        .contextMenu {
            Button(role: .destructive, action: onDelete) {
                Label("Löschen", systemImage: "trash")
            }
        }
    }

    private var selectionButton: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 5) {
                Text(item.text.replacingOccurrences(of: "\n", with: " "))
                    .font(FontBook.sans(13))
                    .foregroundStyle(T.ink)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 8) {
                    Sparkline(values: item.spark)
                    Text(duration)
                    Text("\(Int(item.factor))×")
                    Spacer(minLength: 0)
                    Text(time)
                }
                .font(FontBook.mono(10.5))
                .foregroundStyle(T.ink3)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 9)
                    .fill(active ? T.surface : Color.clear)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(active ? T.line : Color.clear, lineWidth: 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: 9))
        }
        .buttonStyle(.plain)
        .linkCursor()
    }

    private var duration: String {
        let total = Int(item.seconds)
        return String(format: "%d:%02d", total / 60, total % 60)
    }

    private var time: String {
        let calendar = Calendar.current
        if calendar.isDateInToday(item.date) {
            return item.date.formatted(.dateTime.hour().minute())
        }
        if calendar.isDateInYesterday(item.date) { return "Gestern" }
        return item.date.formatted(.dateTime.day().month(.abbreviated))
    }
}

struct ModelCard: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                // The whole model switch, in one dropdown: no second screen for it.
                Menu {
                    ForEach(ModelSpec.all) { candidate in
                        Button {
                            Task { await model.use(candidate) }
                        } label: {
                            let mark = candidate == model.spec ? "✓  " : "     "
                            let state = model.isInstalled(candidate)
                                ? ""
                                : "  ·  \(candidate.megabytes) MB laden"
                            Text("\(mark)\(candidate.title)\(state)")
                        }
                    }
                    let removable = model.installedModels.filter { $0 != model.spec }
                    if !removable.isEmpty {
                        Divider()
                        ForEach(removable) { other in
                            Button("\(other.title) löschen") {
                                Task { await model.deleteModel(other) }
                            }
                        }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(model.spec.title)
                            .font(FontBook.sans(13, .semibold))
                            .foregroundStyle(T.ink)
                        Image(systemName: "chevron.up.chevron.down")
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(T.ink3)
                    }
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .linkCursor()
                Spacer()
                Text("\(model.spec.megabytes) MB").font(FontBook.mono(11)).foregroundStyle(T.ink3)
            }
            // Two lines at most: the dropdown above already names the model.
            Text(model.spec.detail)
                .font(FontBook.sans(12))
                .foregroundStyle(T.ink2)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
            HStack(spacing: 14) {
                Button { model.openRecordings() } label: {
                    Label("Aufnahmen", systemImage: "folder")
                        .font(FontBook.sans(12))
                        .foregroundStyle(T.ink2)
                }
                .buttonStyle(.plain)
                .linkCursor()
                Button { model.openModelFolder() } label: {
                    Label("Modellordner", systemImage: "shippingbox")
                        .font(FontBook.sans(12))
                        .foregroundStyle(T.ink2)
                }
                .buttonStyle(.plain)
                .linkCursor()
                Spacer(minLength: 0)
            }
            .padding(.top, 10)
            .padding(.vertical, 0)
            .overlay(alignment: .top) {
                Rectangle().fill(T.line).frame(height: 1).offset(y: 0)
            }
            .padding(.top, 10)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 12).fill(T.surface))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(T.line, lineWidth: 1))
        .padding(12)
    }
}

// MARK: - Main

struct MainPanel: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            RecorderSection()
            DocSection()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay {
            if model.screen == .nomodel || model.screen == .preparing {
                Onboarding()
            }
        }
    }
}

struct RecorderSection: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        HStack(alignment: .center, spacing: 28) {
            RecordButton(
                isRecording: model.screen == .recording,
                enabled: model.engineState == .ready,
                level: model.levels.last ?? 0
            ) {
                Task { await model.toggleRecording() }
            }

            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline, spacing: 14) {
                    Text(model.secondsString)
                        .font(FontBook.mono(40))
                        .monospacedDigit()
                        .foregroundStyle(model.screen == .recording ? T.ink : T.ink3)
                    HStack(spacing: 8) {
                        if model.screen == .recording {
                            Circle().fill(T.ember).frame(width: 8, height: 8)
                        }
                        Text(label)
                            .font(FontBook.sans(13))
                            .foregroundStyle(T.ink2)
                    }
                }

                Waveform(levels: model.levels, state: model.screen)
                    .padding(.top, 12)

                HStack(spacing: 10) {
                    LanguageChip()
                    MicrophoneChip()
                    HStack(spacing: 4) {
                        Text("Sprache wird automatisch erkannt ·")
                        Kbd("⌘R")
                    }
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink3)
                }
                .padding(.top, 12)
            }
            Spacer(minLength: 0)
        }
        .padding(.top, 30)
        .padding(.horizontal, 36)
        .padding(.bottom, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) {
            Rectangle().fill(T.line).frame(height: 1)
        }
    }

    private var label: String {
        switch model.screen {
        case .recording: return "Aufnahme läuft"
        case .transcribing: return "Wird transkribiert"
        case .done: return "Fertig"
        case .preparing: return "Modell wird vorbereitet"
        case .nomodel: return "Kein Modell geladen"
        case .ready: return "Bereit zum Diktieren"
        }
    }
}

struct LanguageChip: View {
    @EnvironmentObject private var model: AppModel
    @State private var open = false

    var body: some View {
        Button { open.toggle() } label: {
            Chip {
                Image(systemName: "globe").font(.system(size: 11))
                Text(model.language.name)
                    .font(FontBook.sans(12, .medium))
                    .foregroundStyle(T.ink)
                if let wer = model.language.fleursWER {
                    Text("\(de(wer, 1)) % WER")
                        .font(FontBook.mono(10.5))
                        .foregroundStyle(T.ink3)
                }
            }
        }
        .buttonStyle(.plain)
        .linkCursor()
        .popover(isPresented: $open, arrowEdge: .bottom) { list }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("SPRACHE")
                .font(FontBook.sans(11, .semibold))
                .tracking(0.8)
                .foregroundStyle(T.ink3)
                .padding(.horizontal, 8)
            ScrollView {
                VStack(spacing: 1) {
                    ForEach(SpokenLanguage.all) { language in
                        ChipMenuRow(
                            title: language.name,
                            detail: language.fleursWER.map { "\(de($0, 1)) %" },
                            selected: language.id == model.languageID
                        ) {
                            // Dismiss first, apply on the next tick — dismissing a
                            // popover from inside its own button action is what makes
                            // SwiftUI tear the view down while the action still runs.
                            open = false
                            DispatchQueue.main.async { model.languageID = language.id }
                        }
                    }
                }
            }
            .frame(height: 300)
            Text("Die Sprache erkennt das Modell selbst — die Auswahl ist ein Etikett.")
                .font(FontBook.sans(11))
                .foregroundStyle(T.ink3)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 8)
                .padding(.top, 2)
        }
        .padding(10)
        .frame(width: 260)
    }
}

struct MicrophoneChip: View {
    @EnvironmentObject private var model: AppModel
    @State private var open = false

    var body: some View {
        Button {
            model.refreshDevices()
            open.toggle()
        } label: {
            Chip {
                Image(systemName: "mic").font(.system(size: 11))
                Text(deviceName)
                    .font(FontBook.sans(12, .medium))
                    .foregroundStyle(T.ink)
            }
        }
        .buttonStyle(.plain)
        .linkCursor()
        .popover(isPresented: $open, arrowEdge: .bottom) { list }
    }

    private var deviceName: String {
        guard let device = model.selectedDevice else { return "Kein Mikrofon" }
        return device.name.count > 22 ? String(device.name.prefix(21)) + "…" : device.name
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("MIKROFON")
                .font(FontBook.sans(11, .semibold))
                .tracking(0.8)
                .foregroundStyle(T.ink3)
                .padding(.horizontal, 8)
                .padding(.bottom, 2)
            if model.devices.isEmpty {
                Text("Kein Eingabegerät gefunden")
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink3)
                    .padding(.horizontal, 8)
            } else {
                ForEach(model.devices) { device in
                    ChipMenuRow(
                        title: device.name,
                        selected: device.uid == model.selectedDevice?.uid
                    ) {
                        open = false
                        DispatchQueue.main.async { model.inputDeviceUID = device.uid }
                    }
                }
            }
            Divider().padding(.vertical, 4)
            ChipMenuRow(title: "Geräteliste neu laden", selected: false) {
                model.refreshDevices()
            }
        }
        .padding(10)
        .frame(width: 300)
    }
}

struct ChipMenuRow: View {
    let title: String
    var detail: String? = nil
    let selected: Bool
    let action: () -> Void

    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Text(title)
                    .font(FontBook.sans(13))
                    .foregroundStyle(T.ink)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if let detail {
                    Text(detail).font(FontBook.mono(10.5)).foregroundStyle(T.ink3)
                }
                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(T.ember)
                    .opacity(selected ? 1 : 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 6).fill(hover ? T.surface2 : Color.clear))
            .contentShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .linkCursor()
        .onHover { hover = $0 }
    }
}

struct DocSection: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.snapshotMode) private var snapshotMode

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                Text("TRANSKRIPT")
                    .font(FontBook.sans(11, .semibold))
                    .tracking(0.9)
                    .foregroundStyle(T.ink3)
                if model.isLive {
                    HStack(spacing: 5) {
                        Circle().fill(T.ember).frame(width: 6, height: 6)
                        Text("LIVE")
                            .font(FontBook.sans(11, .semibold))
                            .tracking(0.8)
                            .foregroundStyle(T.ember)
                    }
                }
                if model.isEditing {
                    Text("· von Hand bearbeitet")
                        .font(FontBook.sans(11))
                        .foregroundStyle(T.amber)
                }
                Spacer()
                if let stats = model.stats, !model.isTranscribing {
                    HStack(spacing: 6) {
                        StatChip("\(de(stats.audioSeconds, 1)) s Audio")
                        StatChip("\(Int(stats.decodeMilliseconds)) ms")
                        StatChip("\(Int(stats.factor))× Echtzeit", hot: true)
                    }
                }
            }

            paper
                .frame(maxHeight: .infinity)

            HStack(spacing: 8) {
                Button { model.copyTranscript() } label: {
                    Label("Kopieren", systemImage: "doc.on.doc")
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(model.transcript.isEmpty)

                Button { model.saveTranscript() } label: {
                    Label("Sichern", systemImage: "square.and.arrow.down")
                }
                .buttonStyle(GhostButtonStyle())
                .disabled(model.transcript.isEmpty)

                Button { model.isEditing.toggle() } label: {
                    Label(model.isEditing ? "Fertig" : "Bearbeiten",
                          systemImage: model.isEditing ? "checkmark" : "pencil")
                }
                .buttonStyle(GhostButtonStyle())
                .disabled(model.transcript.isEmpty)

                Spacer()

                if let toast = model.toast {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark").font(.system(size: 10, weight: .bold))
                        Text(toast)
                    }
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.signal)
                    .transition(.opacity)
                }
            }
        }
        .padding(.top, 26)
        .padding(.horizontal, 36)
        .padding(.bottom, 22)
    }

    private var paper: some View {
        ZStack {
            T.surface

            if model.isTranscribing {
                skeleton
            } else if model.transcript.isEmpty {
                empty
            } else if model.isEditing {
                TextEditor(text: $model.transcript)
                    .font(FontBook.serif(25))
                    .lineSpacing(10)
                    .foregroundStyle(T.ink)
                    .scrollContentBackground(.hidden)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 16)
            } else if snapshotMode {
                transcriptText
            } else {
                ScrollView { transcriptText }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: T.paperRadius))
        .background(
            RoundedRectangle(cornerRadius: T.paperRadius)
                .fill(T.surface)
                .shadow(color: .black.opacity(0.04), radius: 3, y: 1)
        )
        .overlay(
            RoundedRectangle(cornerRadius: T.paperRadius)
                .strokeBorder(
                    model.isEditing || model.isDragTarget ? T.ember : T.line,
                    lineWidth: model.isEditing ? 2 : 1
                )
        )
        .overlay(
            RoundedRectangle(cornerRadius: T.paperRadius)
                .strokeBorder(T.emberSoft, lineWidth: 6)
                .opacity(model.isEditing || model.isDragTarget ? 1 : 0)
        )
    }

    private var transcriptText: some View {
        Group {
            if model.isLive {
                LiveTranscriptText(text: model.transcript)
            } else {
                Text(model.transcript)
            }
        }
        .font(FontBook.serif(25))
        .lineSpacing(10)
        .foregroundStyle(T.ink)
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .padding(.horizontal, 26)
        .padding(.vertical, 22)
    }

    private var empty: some View {
        VStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(style: StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                .foregroundStyle(T.lineStrong)
                .frame(width: 46, height: 46)
                .overlay(
                    Image(systemName: "arrow.down")
                        .font(.system(size: 16, weight: .regular))
                        .foregroundStyle(T.ink3)
                )
                .padding(.bottom, 6)
            Text("Sprich einfach los.")
                .font(FontBook.serif(28, italic: true))
                .foregroundStyle(T.ink2)
            Text("Oder zieh eine Audiodatei hierher.")
                .font(FontBook.sans(13))
                .foregroundStyle(T.ink3)
        }
    }

    private var skeleton: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Spinner()
                Text("Dekodiere auf der Neural Engine …")
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink3)
            }
            .padding(.bottom, 14)
            ShimmerBar(widthFraction: 1.0).padding(.bottom, 16)
            ShimmerBar(widthFraction: 0.92).padding(.bottom, 16)
            ShimmerBar(widthFraction: 0.76).padding(.bottom, 16)
            ShimmerBar(widthFraction: 0.54)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 26)
        .padding(.vertical, 22)
    }
}

// MARK: - Model catalogue

/// One entry of the catalogue. All of them share the same bundle layout, so the
/// difference is which model you want, not whether it will work.
struct ModelRow: View {
    let spec: ModelSpec
    let selected: Bool
    let installed: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 11) {
                ZStack {
                    Circle()
                        .strokeBorder(selected ? T.ember : T.lineStrong, lineWidth: 1.5)
                        .frame(width: 15, height: 15)
                    if selected {
                        Circle().fill(T.ember).frame(width: 7, height: 7)
                    }
                }
                .padding(.top, 2)

                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 7) {
                        Text(spec.title)
                            .font(FontBook.sans(13, .semibold))
                            .foregroundStyle(T.ink)
                        if spec.recommended {
                            Text("empfohlen")
                                .font(FontBook.mono(9))
                                .foregroundStyle(T.ember)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Capsule().fill(T.emberSoft))
                        }
                        Spacer(minLength: 8)
                        Text("\(spec.megabytes) MB")
                            .font(FontBook.mono(10))
                            .foregroundStyle(T.ink3)
                    }
                    Text(spec.detail)
                        .font(FontBook.sans(11.5))
                        .foregroundStyle(T.ink2)
                        .fixedSize(horizontal: false, vertical: true)
                    if installed {
                        Text("installiert")
                            .font(FontBook.mono(9))
                            .foregroundStyle(T.signal)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 10)
                    .fill(selected ? T.surface2 : Color.clear)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(selected ? T.line : Color.clear, lineWidth: 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain)
        .pointerStyle(.link)
    }
}

// MARK: - Onboarding

struct Onboarding: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ZStack {
            T.win
            VStack(spacing: 0) {
                Orb()
                    .padding(.bottom, 26)
                (
                    Text("Dein Diktat bleibt ") +
                    Text("auf diesem Mac.").italic().foregroundColor(T.ember)
                )
                .font(FontBook.serif(38))
                .foregroundStyle(T.ink)
                .lineSpacing(2)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)

                Text("Das Modell läuft komplett lokal auf der Neural Engine. Einmal laden – danach braucht die App nie wieder Internet.")
                    .font(FontBook.sans(14))
                    .lineSpacing(4)
                    .foregroundStyle(T.ink2)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 12)
                    .padding(.bottom, 24)

                HStack(spacing: 8) {
                    Chip { Text("\(model.spec.megabytes) MB") }
                    Chip { Text(model.spec.languageLabel) }
                    Chip { Text("≈ 6,7 % WER Deutsch") }
                }
                .padding(.bottom, 26)

                content
            }
            .frame(maxWidth: 440)
            .padding(24)
        }
    }

    @ViewBuilder
    private var content: some View {
        switch model.modelStatus {
        case .absent:
            Button("Modell laden") { Task { await model.downloadModel() } }
                .buttonStyle(PrimaryButtonStyle(big: true))
        case .downloading:
            VStack(spacing: 8) {
                progressBar(model.downloadFraction)
                Text(model.downloadLabel)
                    .font(FontBook.mono(11))
                    .foregroundStyle(T.ink3)
            }
        case .verifying:
            VStack(spacing: 10) {
                Spinner()
                Text("Prüfsummen werden geprüft …")
                    .font(FontBook.mono(11))
                    .foregroundStyle(T.ink3)
            }
        case .ready:
            VStack(spacing: 10) {
                Spinner()
                Text("Einmalige Kompilierung für die Neural Engine · \(model.loadElapsed)s")
                    .font(FontBook.mono(11))
                    .foregroundStyle(T.ink3)
                Text("Danach startet das Modell in etwa einer Sekunde.")
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink3)
            }
        case .failed(let message):
            VStack(spacing: 12) {
                Text(message)
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ember)
                    .multilineTextAlignment(.center)
                Button("Erneut versuchen") { Task { await model.downloadModel() } }
                    .buttonStyle(PrimaryButtonStyle(big: true))
            }
        }
    }

    private func progressBar(_ fraction: Double) -> some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: 3)
                    .fill(T.surface2)
                    .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(T.line, lineWidth: 1))
                RoundedRectangle(cornerRadius: 3)
                    .fill(LinearGradient(colors: [T.ember2, T.ember], startPoint: .leading, endPoint: .trailing))
                    .frame(width: max(0, min(1, fraction)) * geometry.size.width)
            }
        }
        .frame(height: 6)
    }
}


/// The growing transcript while dictating: a blinking ember caret marks the end,
/// exactly like the mockup's typing state.
struct LiveTranscriptText: View {
    let text: String

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.55)) { context in
            let on = Int(context.date.timeIntervalSinceReferenceDate / 0.55) % 2 == 0
            Text(text) + Text("▌").foregroundColor(on ? T.ember : .clear)
        }
    }
}


// MARK: - Push-to-talk

struct PushToTalkPill: View {
    @EnvironmentObject private var model: AppModel
    @State private var open = false

    var body: some View {
        Button {
            open.toggle()
            DispatchQueue.main.async { model.applyPushToTalk() }
        } label: {
            TitlePill(dot: dotColor, icon: "keyboard", text: label)
        }
        .buttonStyle(.plain)
        .linkCursor()
        .popover(isPresented: $open, arrowEdge: .bottom) { settings }
    }

    private var label: String {
        guard model.pttEnabled else { return "Push-to-Talk" }
        guard model.accessibilityTrusted else { return "Bedienungshilfen fehlen" }
        return "\(model.pttKey.title) halten"
    }

    private var dotColor: Color {
        guard model.pttEnabled else { return T.ink3 }
        return model.accessibilityTrusted ? T.signal : T.amber
    }

    private var settings: some View { PushToTalkSettings() }

}


/// The push-to-talk popover as a two-column grid: labels on the left, every control
/// starting on the same x. A flat list of right-aligned controls looks ragged.
public struct PushToTalkSettings: View {
    @EnvironmentObject private var model: AppModel

    public init() {}

    public var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
            header("PUSH-TO-TALK")

            GridRow {
                label("Aktiv")
                Toggle("", isOn: $model.pttEnabled)
                    .toggleStyle(.switch)
                    .labelsHidden()
            }
            GridRow {
                label("Taste")
                Picker("", selection: $model.pttKey) {
                    ForEach(TriggerKey.allCases) { key in
                        Text(key.title).tag(key)
                    }
                }
                .labelsHidden()
                .fixedSize()
                .disabled(!model.pttEnabled)
            }

            divider
            header("ZIEL")
            GridRow {
                label("App")
                Picker("", selection: $model.targetBundleID) {
                    Text("Aktives Fenster").tag(String?.none)
                    if !model.bindableApps.isEmpty {
                        Divider()
                        ForEach(model.bindableApps) { app in
                            Text(app.name).tag(String?.some(app.bundleID))
                        }
                    }
                }
                .labelsHidden()
                .fixedSize()
            }
            GridRow {
                caption(model.targetBundleID == nil
                        ? "Zusätzlich wählbar: eine feste App. Ohne Auswahl geht der Text dorthin, wo der Fokus beim Loslassen ist."
                        : "Der Text geht immer in diese App; ist sie im Hintergrund, wird sie kurz nach vorn geholt.")
                    .gridCellColumns(2)
            }
            GridRow {
                label("Fokus")
                Toggle("", isOn: $model.returnFocusAfterInsert)
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .disabled(model.targetBundleID == nil)
            }
            GridRow {
                caption("Gibt den Fokus nach dem Einfügen an die App zurück, in der du gerade warst.")
                    .gridCellColumns(2)
            }
            GridRow {
                HStack(spacing: 8) {
                    Button("Testtext senden") { model.sendTestInsertion() }
                        .buttonStyle(GhostButtonStyle())
                    caption("Nimmt denselben Weg wie ein Diktat.")
                }
                .gridCellColumns(2)
            }

            divider
            header("AUSGABE")

            GridRow {
                label("Einfügen")
                Picker("", selection: $model.insertMode) {
                    ForEach(AppModel.InsertMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .frame(width: 180)
            }
            GridRow {
                label("Enter")
                Toggle("", isOn: $model.pressReturnAfterInsert)
                    .toggleStyle(.switch)
                    .labelsHidden()
            }
            GridRow {
                caption("Wird hinterher gesendet — praktisch, wenn der Text ein Befehl im Terminal ist.")
                    .gridCellColumns(2)
            }

            divider
            header("BERECHTIGUNG")

            if model.accessibilityTrusted {
                GridRow {
                    HStack(spacing: 6) {
                        Circle().fill(T.signal).frame(width: 6, height: 6)
                        Text("Bedienungshilfen erlaubt")
                            .font(FontBook.sans(12))
                            .foregroundStyle(T.ink2)
                    }
                    .gridCellColumns(2)
                }
            } else {
                GridRow {
                    Text("DictaFlow braucht die Bedienungshilfen, um Tasten zu hören und Text einzufügen.")
                        .font(FontBook.sans(12))
                        .foregroundStyle(T.ink2)
                        .fixedSize(horizontal: false, vertical: true)
                        .gridCellColumns(2)
                }
                GridRow {
                    HStack(spacing: 8) {
                        Button("Öffnen") { model.requestAccessibility() }
                            .buttonStyle(GhostButtonStyle())
                        Button("Prüfen") { model.applyPushToTalk() }
                            .buttonStyle(GhostButtonStyle())
                        Button("Neu starten") { model.relaunch() }
                            .buttonStyle(GhostButtonStyle())
                    }
                    .gridCellColumns(2)
                }
                GridRow {
                    caption("Steht in den Systemeinstellungen schon ein Haken, gehört er zu einer älteren Programmversion — Eintrag entfernen und neu hinzufügen.")
                        .gridCellColumns(2)
                }
            }

            divider
            GridRow {
                caption("Taste halten, sprechen, loslassen. Esc verwirft die Aufnahme.")
                    .gridCellColumns(2)
            }
        }
        .padding(14)
        .frame(width: 330)
        .onAppear { model.refreshBindableApps() }
    }

    private var divider: some View {
        GridRow {
            Divider().gridCellColumns(2)
        }
    }

    private func header(_ text: String) -> some View {
        GridRow {
            Text(text)
                .font(FontBook.sans(10.5, .semibold))
                .tracking(0.8)
                .foregroundStyle(T.ink3)
                .gridCellColumns(2)
                .padding(.top, 2)
        }
    }

    private func label(_ text: String) -> some View {
        Text(text)
            .font(FontBook.sans(12))
            .foregroundStyle(T.ink2)
            .gridColumnAlignment(.leading)
    }

    private func caption(_ text: String) -> some View {
        Text(text)
            .font(FontBook.sans(11))
            .foregroundStyle(T.ink3)
            .fixedSize(horizontal: false, vertical: true)
    }
}


// MARK: - Own window buttons

/// Drawn by us because the system buttons own the left corner. Only used when the
/// brand sits flush at the edge (DF_OWN_BUTTONS=1).
struct WindowButtons: View {
    var body: some View {
        HStack(spacing: 8) {
            dot(.red, help: "Schließen") { NSApp.windows.first?.performClose(nil) }
            dot(.yellow, help: "Minimieren") { NSApp.windows.first?.miniaturize(nil) }
            dot(.green, help: "Zoom") { NSApp.windows.first?.zoom(nil) }
        }
    }

    private func dot(_ color: Color, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Circle().fill(color.opacity(0.85)).frame(width: 12, height: 12)
        }
        .buttonStyle(.plain)
        .help(help)
    }
}
