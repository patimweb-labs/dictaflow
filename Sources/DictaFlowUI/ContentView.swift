import SwiftUI
import AppKit
import Combine
import DictaFlowKit

public struct ContentView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.snapshotMode) private var snapshotMode
    @Environment(\.openSettings) private var openSettings

    public init() {}

    public var body: some View {
        HStack(spacing: 0) {
            Sidebar()
            VStack(spacing: 0) {
                MainHeader()
                if let problem = model.problem {
                    ProblemBanner(problem: problem)
                        .padding(.horizontal, 28)
                        .padding(.top, 14)
                        .transition(.move(edge: .top).combined(with: .opacity))
                }
                MainPanel()
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay(alignment: .bottomTrailing) { ToastView() }
        }
        .animation(.easeOut(duration: 0.18), value: model.problem)
        .background(T.win)
        .frame(minWidth: 960, minHeight: 620)
        .background {
            if !snapshotMode {
                WindowReader { window in WindowChrome.attach(to: window) }
            }
        }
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
            // The user may have granted Accessibility (or plugged in a microphone)
            // while we were in the background.
            model.applyPushToTalk()
            model.refreshDevices()
        }
        .task {
            // Dev aid: `--capture-settings` renders the settings window.
            if CommandLine.arguments.contains("--capture-settings") {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                openSettings()
            }
        }
        .onKeyPress(.space) {
            guard model.screen == .ready || model.screen == .done || model.screen == .recording else {
                return .ignored
            }
            guard !model.isEditing, !model.pttHeld else { return .ignored }
            Task { await model.toggleRecording() }
            return .handled
        }
    }
}

// MARK: - Header

/// The main column's header: status on the right, the window's drag area everywhere.
struct MainHeader: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        HStack(spacing: 8) {
            Spacer(minLength: 0)
            PushToTalkPill()
            TitlePill(icon: "lock.fill", text: "Offline")
                .help("Nach dem Modelldownload spricht DictaFlow mit niemandem mehr.")
            EnginePill()
        }
        .padding(.horizontal, 16)
        .frame(height: WindowChrome.headerHeight)
        .frame(maxWidth: .infinity)
        .background(T.win)
        .overlay(alignment: .bottom) { Rectangle().fill(T.line).frame(height: 1) }
        .contentShape(Rectangle())
        .gesture(WindowDragGesture())
        .allowsWindowActivationEvents(true)
    }
}

struct EnginePill: View {
    @EnvironmentObject private var model: AppModel
    @State private var open = false

    var body: some View {
        Button { open.toggle() } label: {
            TitlePill(dot: dotColor, text: text)
        }
        .buttonStyle(.plain)
        .linkCursor()
        .help("Modell wechseln")
        .popover(isPresented: $open, arrowEdge: .bottom) {
            ModelPicker { open = false }
        }
    }

    private var text: String {
        if model.isDownloading { return "Lädt \(Int(model.downloadFraction * 100)) %" }
        if model.engineFailure != nil { return "\(model.spec.title) · Fehler" }
        switch model.screen {
        case .nomodel: return "Kein Modell"
        case .preparing: return "\(model.spec.title) · lädt \(model.loadElapsed) s"
        case .recording: return "Hört zu"
        case .transcribing: return "Dekodiert …"
        default: return "\(model.spec.title) · Neural Engine"
        }
    }

    private var dotColor: Color {
        if model.isDownloading { return T.amber }
        if model.engineFailure != nil { return T.ember }
        switch model.screen {
        case .nomodel: return T.ink3
        case .preparing, .transcribing: return T.amber
        case .recording: return T.ember
        default: return T.signal
        }
    }
}

struct PushToTalkPill: View {
    @EnvironmentObject private var model: AppModel
    @State private var open = false

    var body: some View {
        Button {
            model.applyPushToTalk()
            open.toggle()
        } label: {
            TitlePill(dot: dotColor, icon: "keyboard", text: label)
        }
        .buttonStyle(.plain)
        .linkCursor()
        .help("Push-to-Talk: Taste halten, sprechen, loslassen")
        .popover(isPresented: $open, arrowEdge: .bottom) {
            PushToTalkQuick { open = false }
        }
    }

    private var label: String {
        guard model.pttEnabled else { return "Push-to-Talk aus" }
        guard model.accessibilityTrusted else { return "Freigabe fehlt" }
        return "\(model.pttKey.title) halten"
    }

    private var dotColor: Color {
        guard model.pttEnabled else { return T.ink3 }
        if model.pttHeld { return T.ember }
        return model.accessibilityTrusted ? T.signal : T.amber
    }
}

/// The header popover: the three things you change often, the rest in Settings.
struct PushToTalkQuick: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settingsTab") private var settingsTab = SettingsTab.general.rawValue
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .center) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Push-to-Talk")
                        .font(FontBook.sans(13, .semibold))
                        .foregroundStyle(T.ink)
                    Text("Diktieren in jede App")
                        .font(FontBook.sans(11.5))
                        .foregroundStyle(T.ink3)
                }
                Spacer()
                Toggle("", isOn: $model.pttEnabled)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
            }
            .padding(.bottom, 12)

            if model.pttEnabled && !model.accessibilityTrusted {
                PermissionCallout()
                    .padding(.bottom, 12)
            }

            PopoverRow("Taste") {
                Picker("", selection: $model.pttKey) {
                    ForEach(TriggerKey.allCases) { Text($0.title).tag($0) }
                }
                .labelsHidden()
                .fixedSize()
            }
            .disabled(!model.pttEnabled)

            PopoverRow("Einfügen") {
                Picker("", selection: $model.insertMode) {
                    ForEach(AppModel.InsertMode.allCases) { Text($0.title).tag($0) }
                }
                .labelsHidden()
                .fixedSize()
            }
            .disabled(!model.pttEnabled)

            PopoverRow("Danach ↩︎") {
                Toggle("", isOn: $model.pressReturnAfterInsert)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
            }
            .disabled(!model.pttEnabled)

            Text("Halten, sprechen, loslassen. Esc verwirft. Kurze Tipper und Kürzel wie ⌥L lösen nichts aus.")
                .font(FontBook.sans(11.5))
                .foregroundStyle(T.ink3)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 10)

            Divider().padding(.vertical, 12)

            Button {
                settingsTab = SettingsTab.pushToTalk.rawValue
                dismiss()
                openSettings()
            } label: {
                HStack {
                    Text("Ziel-App, Fokus und mehr …")
                    Spacer()
                    Image(systemName: "gearshape")
                }
                .font(FontBook.sans(12.5, .medium))
                .foregroundStyle(T.ink2)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .linkCursor()
        }
        .padding(16)
        .frame(width: 300)
    }
}

/// Label left, control right, one consistent row height — the popover's grid.
struct PopoverRow<Control: View>: View {
    let title: String
    let control: Control

    init(_ title: String, @ViewBuilder control: () -> Control) {
        self.title = title
        self.control = control()
    }

    var body: some View {
        HStack {
            Text(title)
                .font(FontBook.sans(12.5))
                .foregroundStyle(T.ink2)
            Spacer(minLength: 12)
            control
        }
        .frame(minHeight: 30)
    }
}

/// Shown wherever push-to-talk is on but macOS has not granted Accessibility.
struct PermissionCallout: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 11))
                    .foregroundStyle(T.amber)
                Text("macOS muss DictaFlow die Bedienungshilfen erlauben, damit Tasten erkannt und Text eingefügt werden.")
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink2)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 6) {
                Button("Erlauben …") { model.requestAccessibility() }
                    .buttonStyle(GhostButtonStyle(small: true))
                Button("Neu starten") { model.relaunch() }
                    .buttonStyle(GhostButtonStyle(small: true))
                    .help("macOS meldet eine neue Freigabe manchmal erst nach einem Neustart der App.")
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 9).fill(T.amber.opacity(0.10)))
        .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(T.amber.opacity(0.25), lineWidth: 1))
    }
}

// MARK: - Problems and toasts

struct ProblemBanner: View {
    @EnvironmentObject private var model: AppModel
    let problem: Problem

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: "exclamationmark.circle.fill")
                .font(.system(size: 14))
                .foregroundStyle(T.ember)
            Text(problem.message)
                .font(FontBook.sans(12.5))
                .foregroundStyle(T.ink)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            Spacer(minLength: 8)
            if let action = problem.action, let title = problem.actionTitle {
                Button(title) { model.resolve(action) }
                    .buttonStyle(GhostButtonStyle(small: true))
            }
            Button { model.dismissProblem() } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(T.ink3)
                    .frame(width: 22, height: 22)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .linkCursor()
            .help("Ausblenden")
        }
        .padding(.leading, 12)
        .padding(.trailing, 6)
        .padding(.vertical, 8)
        .background(RoundedRectangle(cornerRadius: 10).fill(T.emberSoft))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(T.ember.opacity(0.25), lineWidth: 1))
    }
}

struct ToastView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        ZStack {
            if let toast = model.toast {
                HStack(spacing: 7) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 12))
                        .foregroundStyle(T.signal)
                    Text(toast)
                        .font(FontBook.sans(12.5, .medium))
                        .foregroundStyle(T.ink)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Capsule().fill(T.surface).shadow(color: .black.opacity(0.12), radius: 12, y: 4))
                .overlay(Capsule().strokeBorder(T.line, lineWidth: 1))
                .transition(.move(edge: .trailing).combined(with: .opacity))
                .id(toast)
            }
        }
        .padding(.trailing, 36)
        .padding(.bottom, 25)
        .animation(.spring(duration: 0.28), value: model.toast)
        .allowsHitTesting(false)
    }
}

// MARK: - Sidebar

struct Sidebar: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.snapshotMode) private var snapshotMode
    @State private var confirmClear = false

    var body: some View {
        VStack(spacing: 0) {
            brandRow

            HStack {
                Text("VERLAUF")
                    .font(FontBook.sans(11, .semibold))
                    .tracking(0.9)
                    .foregroundStyle(T.ink3)
                if !model.history.isEmpty {
                    Text("\(model.history.count)")
                        .font(FontBook.sans(11, .semibold))
                        .foregroundStyle(T.ink3.opacity(0.8))
                }
                Spacer()
                if !model.history.isEmpty {
                    Menu {
                        Button("Verlauf leeren …", role: .destructive) { confirmClear = true }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(T.ink3)
                            .frame(width: 22, height: 18)
                            .contentShape(Rectangle())
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .linkCursor()
                    .help("Verlauf")
                }
            }
            .padding(.leading, 20)
            .padding(.trailing, 14)
            .padding(.top, 10)
            .padding(.bottom, 6)

            if model.history.isEmpty {
                emptyHistory
            } else if snapshotMode {
                historyList.frame(maxHeight: .infinity, alignment: .top)
            } else {
                ScrollView { historyList }
                    .scrollIndicators(.automatic)
                    .frame(maxHeight: .infinity)
            }

            ModelCard()
        }
        .frame(width: T.sidebarWidth)
        .frame(maxHeight: .infinity)
        .background(T.side)
        .overlay(alignment: .trailing) {
            Rectangle().fill(T.line).frame(width: 1)
        }
        .confirmationDialog("Den ganzen Verlauf löschen?", isPresented: $confirmClear) {
            Button("Verlauf löschen", role: .destructive) { model.clearHistory() }
        } message: {
            Text("Die Texte sind danach weg. Gespeicherte Aufnahmen bleiben im Aufnahmeordner.")
        }
    }

    /// Window buttons and brand on one line, in the sidebar's own column.
    private var brandRow: some View {
        ZStack(alignment: .leading) {
            if snapshotMode {
                FakeLights().padding(.leading, WindowChrome.lightsInset)
            }
            HStack(spacing: 8) {
                BrandMark(size: 26)
                Text("DictaFlow")
                    .font(FontBook.sans(14, .semibold))
                    .tracking(-0.1)
                    .foregroundStyle(T.ink)
            }
            .padding(.leading, WindowChrome.brandInset)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: WindowChrome.headerHeight)
        .contentShape(Rectangle())
        .gesture(WindowDragGesture())
        .allowsWindowActivationEvents(true)
    }

    private var emptyHistory: some View {
        VStack(spacing: 6) {
            Image(systemName: "text.bubble")
                .font(.system(size: 20, weight: .light))
                .foregroundStyle(T.ink3)
                .padding(.bottom, 4)
            Text("Noch keine Diktate")
                .font(FontBook.sans(12.5, .medium))
                .foregroundStyle(T.ink2)
            Text("Was du diktierst, landet hier.")
                .font(FontBook.sans(11.5))
                .foregroundStyle(T.ink3)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.bottom, 40)
    }

    private var historyList: some View {
        LazyVStack(spacing: 2) {
            ForEach(model.history) { item in
                HistoryRow(item: item, active: model.currentHistoryID == item.id) {
                    model.selectHistory(item)
                } onCopy: {
                    model.copy(item)
                } onDelete: {
                    model.removeHistory(item.id)
                }
                .disabled(model.isBusy)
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
    let onCopy: () -> Void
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
                        .frame(width: 22, height: 22)
                        .background(Circle().fill(T.surface))
                        .overlay(Circle().strokeBorder(trashHover ? T.ember.opacity(0.3) : T.line, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .linkCursor()
                .onHover { trashHover = $0 }
                .help("Löschen")
                .padding(6)
                .transition(.opacity)
            }
        }
        .onHover { hover = $0 }
        .animation(.easeOut(duration: 0.12), value: hover)
        .contextMenu {
            Button(action: onCopy) { Label("Kopieren", systemImage: "doc.on.doc") }
            Divider()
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
                    .padding(.trailing, hover ? 18 : 0)
                HStack(spacing: 8) {
                    Sparkline(values: item.spark)
                    Text(duration)
                    Spacer(minLength: 0)
                    Text(time)
                }
                .font(FontBook.mono(10.5))
                .foregroundStyle(T.ink3)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 9)
                    .fill(active ? T.surface : (hover ? T.surface.opacity(0.5) : Color.clear))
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
        let total = Int(item.seconds.rounded())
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

/// The model in use, at the foot of the sidebar. One click opens the picker.
struct ModelCard: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settingsTab") private var settingsTab = SettingsTab.general.rawValue
    @State private var open = false
    @State private var hover = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { open.toggle() } label: {
                HStack(spacing: 10) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 7)
                            .fill(T.surface2)
                            .frame(width: 30, height: 30)
                        Image(systemName: "waveform")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(T.ember)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(model.spec.title)
                            .font(FontBook.sans(13, .semibold))
                            .foregroundStyle(T.ink)
                            .lineLimit(1)
                        HStack(spacing: 5) {
                            Circle().fill(statusColor).frame(width: 6, height: 6)
                            Text(status)
                                .font(FontBook.sans(11.5))
                                .foregroundStyle(T.ink3)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(T.ink3)
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 10).fill(hover ? T.surface2 : Color.clear))
                .contentShape(RoundedRectangle(cornerRadius: 10))
            }
            .buttonStyle(.plain)
            .linkCursor()
            .onHover { hover = $0 }
            .help("Modell wechseln")
            .popover(isPresented: $open, arrowEdge: .trailing) {
                ModelPicker { open = false }
            }

            Rectangle().fill(T.line).frame(height: 1).padding(.horizontal, 10)

            HStack(spacing: 0) {
                footerButton("Aufnahmen", icon: "folder") { model.openRecordings() }
                Spacer(minLength: 0)
                footerButton("Einstellungen", icon: "gearshape") {
                    settingsTab = SettingsTab.general.rawValue
                    openSettings()
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
        }
        .background(RoundedRectangle(cornerRadius: 12).fill(T.surface))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(T.line, lineWidth: 1))
        .padding(12)
    }

    private func footerButton(_ title: String, icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: icon)
                .font(FontBook.sans(12))
                .foregroundStyle(T.ink2)
                .padding(.vertical, 3)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .linkCursor()
    }

    private var status: String {
        if model.isDownloading { return "Wird geladen · \(Int(model.downloadFraction * 100)) %" }
        if model.engineFailure != nil { return "Ließ sich nicht laden" }
        switch model.screen {
        case .nomodel: return "Nicht geladen · \(model.spec.megabytes) MB"
        case .preparing: return "Startet … \(model.loadElapsed) s"
        default:
            let languages = model.spec.languages.count
            return "Bereit · " + (languages > 1 ? "\(languages) Sprachen" : "Englisch")
        }
    }

    private var statusColor: Color {
        if model.isDownloading { return T.amber }
        if model.engineFailure != nil { return T.ember }
        switch model.screen {
        case .nomodel: return T.ink3
        case .preparing: return T.amber
        default: return T.signal
        }
    }
}

// MARK: - Model picker

/// Every model in one list: what it is, whether it is here, and what a click does.
public struct ModelPicker: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settingsTab") private var settingsTab = SettingsTab.general.rawValue
    let dismiss: () -> Void

    public init(dismiss: @escaping () -> Void) {
        self.dismiss = dismiss
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("MODELL")
                .font(FontBook.sans(10.5, .semibold))
                .tracking(0.8)
                .foregroundStyle(T.ink3)
                .padding(.horizontal, 10)
                .padding(.bottom, 6)

            VStack(spacing: 2) {
                ForEach(ModelSpec.all) { candidate in
                    ModelOption(spec: candidate) {
                        let installed = model.isInstalled(candidate)
                        Task { await model.use(candidate) }
                        if installed { dismiss() }
                    }
                }
            }

            if !model.canSwitchModel && (model.isBusy || model.isLoadingEngine) {
                Text("Wechseln geht, sobald Aufnahme oder Laden fertig sind.")
                    .font(FontBook.sans(11))
                    .foregroundStyle(T.ink3)
                    .padding(.horizontal, 10)
                    .padding(.top, 8)
            }

            Divider().padding(.vertical, 10)

            HStack {
                Text("Alles läuft lokal auf der Neural Engine.")
                    .font(FontBook.sans(11))
                    .foregroundStyle(T.ink3)
                Spacer()
                Button("Verwalten …") {
                    settingsTab = SettingsTab.models.rawValue
                    dismiss()
                    openSettings()
                }
                .buttonStyle(.plain)
                .font(FontBook.sans(11.5, .medium))
                .foregroundStyle(T.ink2)
                .linkCursor()
            }
            .padding(.horizontal, 10)
        }
        .padding(10)
        .frame(width: 360)
    }
}

/// One selectable model. Shared by the picker and the onboarding.
struct ModelOption: View {
    @EnvironmentObject private var model: AppModel
    let spec: ModelSpec
    let action: () -> Void

    @State private var hover = false

    private var selected: Bool { model.spec == spec }
    private var installed: Bool { model.isInstalled(spec) }
    private var downloading: Bool { model.downloadingID == spec.id }

    var body: some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 11) {
                ZStack {
                    Circle()
                        .strokeBorder(selected ? T.ember : T.lineStrong, lineWidth: 1.5)
                        .frame(width: 16, height: 16)
                    if selected {
                        Circle().fill(T.ember).frame(width: 8, height: 8)
                    }
                }
                .padding(.top, 1)

                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(spec.title)
                            .font(FontBook.sans(13, .semibold))
                            .foregroundStyle(T.ink)
                        if spec.recommended {
                            Badge("Empfohlen", color: T.ember, fill: T.emberSoft)
                        }
                        Spacer(minLength: 6)
                        trailing
                    }
                    Text(spec.detail)
                        .font(FontBook.sans(11.5))
                        .foregroundStyle(T.ink2)
                        .fixedSize(horizontal: false, vertical: true)
                    if downloading {
                        HStack(spacing: 8) {
                            ProgressBar(fraction: model.downloadFraction)
                            Button("Abbrechen") { model.cancelDownload() }
                                .buttonStyle(.plain)
                                .font(FontBook.sans(11, .medium))
                                .foregroundStyle(T.ink2)
                                .linkCursor()
                        }
                        .padding(.top, 4)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 9)
                    .fill(selected ? T.surface2 : (hover ? T.surface2.opacity(0.6) : Color.clear))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(selected ? T.line : Color.clear, lineWidth: 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: 9))
        }
        .buttonStyle(.plain)
        .linkCursor()
        .onHover { hover = $0 }
        .disabled(!model.canSwitchModel && !selected)
        .contextMenu {
            if installed && !selected {
                Button("\(spec.title) löschen", role: .destructive) {
                    Task { await model.deleteModel(spec) }
                }
            }
        }
    }

    @ViewBuilder
    private var trailing: some View {
        if downloading {
            Text("\(Int(model.downloadFraction * 100)) %")
                .font(FontBook.mono(10.5))
                .foregroundStyle(T.amber)
        } else if installed {
            Badge("Geladen", color: T.signal, fill: T.signalSoft)
        } else {
            HStack(spacing: 3) {
                Image(systemName: "arrow.down.circle")
                    .font(.system(size: 10.5))
                Text("\(spec.megabytes) MB")
            }
            .font(FontBook.mono(10.5))
            .foregroundStyle(T.ink3)
        }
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
                    .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.2), value: model.screen == .nomodel || model.screen == .preparing)
    }
}

struct RecorderSection: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        HStack(alignment: .center, spacing: 28) {
            RecordButton(
                isRecording: model.screen == .recording,
                enabled: model.engineState == .ready && !model.isTranscribing && !model.pttHeld,
                level: model.levels.last ?? 0
            ) {
                Task { await model.toggleRecording() }
            }
            .help(model.screen == .recording ? "Aufnahme beenden (Leertaste)" : "Aufnahme starten (Leertaste)")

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

                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) {
                        LanguageChip()
                        MicrophoneChip()
                        shortcutHint
                    }
                    HStack(spacing: 10) {
                        LanguageChip()
                        MicrophoneChip()
                    }
                    MicrophoneChip()
                }
                .padding(.top, 12)
            }
            Spacer(minLength: 0)
        }
        .padding(.top, 28)
        .padding(.horizontal, 36)
        .padding(.bottom, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) {
            Rectangle().fill(T.line).frame(height: 1)
        }
    }

    private var shortcutHint: some View {
        HStack(spacing: 5) {
            Kbd("Leertaste")
            Text("oder")
            Kbd("⌘R")
            if model.pttEnabled && model.accessibilityTrusted {
                Text("· überall:")
                Kbd(model.pttKey.title)
            }
        }
        .font(FontBook.sans(12))
        .foregroundStyle(T.ink3)
        .fixedSize()
    }

    private var label: String {
        switch model.screen {
        case .recording: return model.pttHeld ? "Hört zu – loslassen zum Einfügen" : "Aufnahme läuft"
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

    private var fixedLanguage: SpokenLanguage? {
        guard model.spec.languages.count == 1, let id = model.spec.languages.first else { return nil }
        return SpokenLanguage.named(id)
    }

    var body: some View {
        if let fixed = fixedLanguage {
            // English-only models: nothing to choose, so nothing to click.
            Chip {
                Image(systemName: "globe").font(.system(size: 11))
                Text(fixed.name)
                    .font(FontBook.sans(12, .medium))
                    .foregroundStyle(T.ink)
            }
            .help("Dieses Modell versteht nur \(fixed.name).")
        } else {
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
            .help("Das Modell erkennt die Sprache selbst. Hier siehst du, wie genau es in deiner Sprache ist.")
            .popover(isPresented: $open, arrowEdge: .bottom) { list }
        }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("DEINE SPRACHE")
                .font(FontBook.sans(10.5, .semibold))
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
            Text("Erkannt wird automatisch — die Auswahl zeigt nur die Fehlerrate (WER) für deine Sprache.")
                .font(FontBook.sans(11))
                .foregroundStyle(T.ink3)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 8)
                .padding(.top, 4)
        }
        .padding(10)
        .frame(width: 270)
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
                Image(systemName: model.selectedDevice == nil ? "mic.slash" : "mic").font(.system(size: 11))
                Text(deviceName)
                    .font(FontBook.sans(12, .medium))
                    .foregroundStyle(model.selectedDevice == nil ? T.ember : T.ink)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: 190, alignment: .leading)
                    .fixedSize(horizontal: true, vertical: false)
            }
        }
        .buttonStyle(.plain)
        .linkCursor()
        .help("Mikrofon wählen")
        .popover(isPresented: $open, arrowEdge: .bottom) { list }
    }

    private var deviceName: String {
        guard let device = model.selectedDevice else { return "Kein Mikrofon" }
        return device.name.count > 26 ? String(device.name.prefix(25)) + "…" : device.name
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("MIKROFON")
                .font(FontBook.sans(10.5, .semibold))
                .tracking(0.8)
                .foregroundStyle(T.ink3)
                .padding(.horizontal, 8)
                .padding(.bottom, 2)
            if model.devices.isEmpty {
                Text("Kein Eingabegerät gefunden")
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ink3)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
            } else {
                ForEach(model.devices) { device in
                    ChipMenuRow(
                        title: device.name,
                        selected: device.uid == model.selectedDevice?.uid
                    ) {
                        open = false
                        DispatchQueue.main.async { model.inputDeviceUID = device.uid }
                    }
                    .disabled(model.isBusy)
                }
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
                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(T.ember)
                    .opacity(selected ? 1 : 0)
                    .frame(width: 12)
                Text(title)
                    .font(FontBook.sans(13))
                    .foregroundStyle(T.ink)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if let detail {
                    Text(detail).font(FontBook.mono(10.5)).foregroundStyle(T.ink3)
                }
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
                    Text("· Bearbeiten — Änderungen landen im Verlauf")
                        .font(FontBook.sans(11))
                        .foregroundStyle(T.ink3)
                }
                Spacer()
                if let stats = model.stats, !model.isTranscribing, !model.isEditing {
                    HStack(spacing: 6) {
                        StatChip("\(de(stats.audioSeconds, 1)) s Audio")
                        if stats.decodeMilliseconds > 0 {
                            StatChip("\(Int(stats.decodeMilliseconds)) ms")
                        }
                        StatChip("\(Int(stats.factor))× Echtzeit", hot: true)
                    }
                }
            }
            .frame(height: 22)

            paper
                .frame(maxHeight: .infinity)

            HStack(spacing: 8) {
                Button { model.copyTranscript() } label: {
                    Label("Kopieren", systemImage: "doc.on.doc")
                }
                .buttonStyle(PrimaryButtonStyle())
                .keyboardShortcut("c", modifiers: [.command, .shift])
                .disabled(model.transcript.isEmpty || model.isLive)

                Button { model.saveTranscript() } label: {
                    Label("Sichern …", systemImage: "square.and.arrow.down")
                }
                .buttonStyle(GhostButtonStyle())
                .disabled(model.transcript.isEmpty || model.isLive)

                Button { model.isEditing.toggle() } label: {
                    Label(model.isEditing ? "Fertig" : "Bearbeiten",
                          systemImage: model.isEditing ? "checkmark" : "pencil")
                }
                .buttonStyle(GhostButtonStyle())
                .disabled(model.transcript.isEmpty || model.isLive || model.isTranscribing)

                Spacer()
            }
        }
        .padding(.top, 22)
        .padding(.horizontal, 36)
        .padding(.bottom, 22)
    }

    private var paper: some View {
        ZStack {
            T.surface

            if model.isTranscribing && model.transcript.isEmpty {
                skeleton
            } else if model.transcript.isEmpty {
                empty
            } else if model.isEditing {
                TextEditor(text: $model.transcript)
                    .font(FontBook.serif(22))
                    .lineSpacing(8)
                    .foregroundStyle(T.ink)
                    .scrollContentBackground(.hidden)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 16)
            } else if snapshotMode {
                transcriptText
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        transcriptText
                        Color.clear.frame(height: 1).id("end")
                    }
                    .onChange(of: model.transcript) { _, _ in
                        if model.isLive { proxy.scrollTo("end", anchor: .bottom) }
                    }
                }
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
                    lineWidth: model.isEditing || model.isDragTarget ? 1.5 : 1
                )
        )
        .overlay(
            RoundedRectangle(cornerRadius: T.paperRadius)
                .strokeBorder(T.emberSoft, lineWidth: 5)
                .opacity(model.isEditing || model.isDragTarget ? 1 : 0)
        )
        .overlay {
            if model.isDragTarget {
                VStack(spacing: 8) {
                    Image(systemName: "waveform.badge.plus")
                        .font(.system(size: 26, weight: .light))
                        .foregroundStyle(T.ember)
                    Text("Loslassen zum Transkribieren")
                        .font(FontBook.sans(14, .medium))
                        .foregroundStyle(T.ink)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(RoundedRectangle(cornerRadius: T.paperRadius).fill(T.surface.opacity(0.92)))
                .allowsHitTesting(false)
            }
        }
    }

    private var transcriptText: some View {
        Group {
            if model.isLive {
                LiveTranscriptText(text: model.transcript)
            } else {
                Text(model.transcript)
            }
        }
        .font(FontBook.serif(22))
        .lineSpacing(8)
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
                .font(FontBook.serif(26, italic: true))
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

// MARK: - Onboarding

struct Onboarding: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.snapshotMode) private var snapshotMode

    var body: some View {
        ZStack {
            T.win
            if snapshotMode {
                page
            } else {
                ScrollView { page }
                    .scrollBounceBehavior(.basedOnSize)
            }
        }
    }

    private var page: some View {
                VStack(spacing: 0) {
                    Orb()
                        .padding(.bottom, 22)
                    (
                        model.engineFailure != nil
                            ? Text("Das Modell ") + Text("startet nicht.").foregroundColor(T.ember)
                            : Text("Dein Diktat bleibt ") + Text("auf diesem Mac.").foregroundColor(T.ember)
                    )
                    .font(FontBook.serif(34))
                    .foregroundStyle(T.ink)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)

                    Text(subtitle)
                        .font(FontBook.sans(14))
                        .lineSpacing(4)
                        .foregroundStyle(T.ink2)
                        .multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 10)
                        .padding(.bottom, 24)

                    content
                }
                .frame(maxWidth: 460)
                .padding(.horizontal, 24)
                .padding(.vertical, 32)
                .frame(maxWidth: .infinity)
    }

    private var subtitle: String {
        if model.engineFailure != nil {
            return "Beim Start des Modells ist etwas schiefgegangen. Meist hilft es, das Modell neu zu laden."
        }
        if model.modelStatus.isReady {
            return "Das Modell wird für die Neural Engine vorbereitet. Beim ersten Mal dauert das etwa eine Minute."
        }
        return "Das Modell läuft komplett lokal auf der Neural Engine. Einmal laden – danach braucht DictaFlow kein Internet mehr."
    }

    @ViewBuilder
    private var content: some View {
        if let failure = model.engineFailure {
            VStack(spacing: 14) {
                Text(failure)
                    .font(FontBook.mono(11))
                    .foregroundStyle(T.ink3)
                    .multilineTextAlignment(.center)
                    .textSelection(.enabled)
                HStack(spacing: 8) {
                    Button("Erneut versuchen") { Task { await model.loadEngine() } }
                        .buttonStyle(GhostButtonStyle())
                    Button("Modell neu laden") { Task { await model.reinstall(model.spec) } }
                        .buttonStyle(PrimaryButtonStyle())
                }
            }
        } else {
            switch model.modelStatus {
            case .absent, .failed:
                chooser
            case .downloading:
                VStack(spacing: 10) {
                    ProgressBar(fraction: model.downloadFraction, height: 6)
                    HStack {
                        Text("\(model.spec.title) · \(model.downloadLabel)")
                            .font(FontBook.mono(11))
                            .foregroundStyle(T.ink3)
                        Spacer()
                        Button("Abbrechen") { model.cancelDownload() }
                            .buttonStyle(GhostButtonStyle(small: true))
                    }
                }
                .frame(maxWidth: 400)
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
                    Text("\(model.statusLine.isEmpty ? "Wird vorbereitet" : model.statusLine) · \(model.loadElapsed) s")
                        .font(FontBook.mono(11))
                        .foregroundStyle(T.ink3)
                    Text("Danach startet das Modell in etwa einer Sekunde.")
                        .font(FontBook.sans(12))
                        .foregroundStyle(T.ink3)
                }
            }
        }
    }

    private var chooser: some View {
        VStack(spacing: 16) {
            VStack(spacing: 2) {
                ForEach(ModelSpec.all) { candidate in
                    ModelOption(spec: candidate) {
                        if model.isInstalled(candidate) {
                            Task { await model.use(candidate) }
                        } else {
                            model.spec = candidate
                        }
                    }
                }
            }
            .padding(6)
            .background(RoundedRectangle(cornerRadius: 12).fill(T.surface))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(T.line, lineWidth: 1))

            if case .failed(let message) = model.modelStatus {
                Text(message)
                    .font(FontBook.sans(12))
                    .foregroundStyle(T.ember)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Button {
                Task { await model.downloadModel() }
            } label: {
                Label(
                    model.modelStatus == .absent
                        ? "\(model.spec.title) laden · \(model.spec.megabytes) MB"
                        : "Erneut versuchen",
                    systemImage: "arrow.down.circle.fill"
                )
            }
            .buttonStyle(PrimaryButtonStyle(big: true))
            .keyboardShortcut(.defaultAction)

            Text("Quelle: Hugging Face · Prüfsummen werden nach dem Laden kontrolliert.")
                .font(FontBook.sans(11))
                .foregroundStyle(T.ink3)
        }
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
