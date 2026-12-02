import SwiftUI
import AppKit
import DictaFlowKit

public enum SettingsTab: String, CaseIterable, Identifiable {
    case general, pushToTalk, models, data
    public var id: String { rawValue }
}

/// The settings window (⌘,). Native grouped forms: every label, control and footnote
/// lines up the way the rest of macOS does it, in light and dark.
public struct SettingsView: View {
    @EnvironmentObject private var model: AppModel
    @AppStorage("settingsTab") private var tab = SettingsTab.general.rawValue

    public init() {}

    public var body: some View {
        TabView(selection: $tab) {
            GeneralSettings()
                .tabItem { Label("Allgemein", systemImage: "gearshape") }
                .tag(SettingsTab.general.rawValue)
            PushToTalkSettings()
                .tabItem { Label("Push-to-Talk", systemImage: "keyboard") }
                .tag(SettingsTab.pushToTalk.rawValue)
            ModelSettings()
                .tabItem { Label("Modelle", systemImage: "waveform") }
                .tag(SettingsTab.models.rawValue)
            DataSettings()
                .tabItem { Label("Daten", systemImage: "externaldrive") }
                .tag(SettingsTab.data.rawValue)
        }
        .frame(width: 540)
        .frame(minHeight: 420)
        .onAppear { model.refreshDevices() }
    }
}

private struct Footnote: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text)
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

// MARK: - Allgemein

struct GeneralSettings: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        Form {
            Section {
                Picker("Mikrofon", selection: Binding(
                    get: { model.selectedDevice?.uid ?? "" },
                    set: { model.inputDeviceUID = $0 }
                )) {
                    if model.devices.isEmpty {
                        Text("Kein Eingabegerät").tag("")
                    }
                    ForEach(model.devices) { device in
                        Text(device.name).tag(device.uid)
                    }
                }
                .disabled(model.isBusy)

                if model.spec.languages.count > 1 {
                    Picker("Deine Sprache", selection: $model.languageID) {
                        ForEach(SpokenLanguage.all) { language in
                            Text(language.name).tag(language.id)
                        }
                    }
                }
            } footer: {
                if model.spec.languages.count > 1 {
                    Footnote("\(model.spec.title) erkennt die Sprache selbst. Die Auswahl zeigt im Hauptfenster nur die Fehlerrate für deine Sprache an.")
                }
            }

            Section {
                Toggle("Beim Anmelden starten", isOn: $model.launchAtLogin)
                Toggle("Anzeige beim Diktieren in anderen Apps", isOn: $model.showHUD)
            } footer: {
                Footnote("DictaFlow läuft weiter, wenn das Fenster zu ist — Push-to-Talk bleibt aktiv. Über das Dock-Symbol kommt das Fenster zurück.")
            }
        }
        .formStyle(.grouped)
    }
}

// MARK: - Push-to-Talk

public struct PushToTalkSettings: View {
    @EnvironmentObject private var model: AppModel

    public init() {}

    public var body: some View {
        Form {
            Section {
                Toggle("Push-to-Talk", isOn: $model.pttEnabled)
                Picker("Taste", selection: $model.pttKey) {
                    ForEach(TriggerKey.allCases) { key in
                        Text(key.title).tag(key)
                    }
                }
                .disabled(!model.pttEnabled)
            } footer: {
                Footnote("Taste halten, sprechen, loslassen — der Text landet in der App, die gerade den Fokus hat. Esc verwirft. Kurze Tipper und Tastenkürzel (etwa ⌥L für @) lösen keine Aufnahme aus.")
            }

            Section("Berechtigung") {
                LabeledContent("Bedienungshilfen") {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(model.accessibilityTrusted ? T.signal : T.amber)
                            .frame(width: 7, height: 7)
                        Text(model.accessibilityTrusted ? "Erlaubt" : "Nicht erlaubt")
                            .foregroundStyle(.secondary)
                    }
                }
                if !model.accessibilityTrusted {
                    HStack {
                        Button("Systemeinstellungen öffnen") { model.requestAccessibility() }
                        Button("Erneut prüfen") { model.applyPushToTalk() }
                        Spacer()
                        Button("App neu starten") { model.relaunch() }
                    }
                    Footnote("Steht DictaFlow dort schon mit Haken, stammt der Eintrag von einer älteren Version: mit „–“ entfernen und neu hinzufügen, dann App neu starten.")
                }
            }

            Section {
                Picker("Ziel", selection: $model.targetBundleID) {
                    Text("Aktives Fenster").tag(String?.none)
                    if !model.bindableApps.isEmpty {
                        Divider()
                        ForEach(model.bindableApps) { app in
                            Text(app.name).tag(String?.some(app.bundleID))
                        }
                    }
                }
                Toggle("Fokus danach zurückgeben", isOn: $model.returnFocusAfterInsert)
                    .disabled(model.targetBundleID == nil)
                LabeledContent("Test") {
                    Button("Testtext senden") { model.sendTestInsertion() }
                }
            } header: {
                Text("Ziel")
            } footer: {
                Footnote(model.targetBundleID == nil
                         ? "Der Text geht dorthin, wo der Fokus beim Loslassen ist. Eine feste App bekommt jedes Diktat, auch wenn sie im Hintergrund ist."
                         : "Jedes Diktat geht in diese App; ist sie im Hintergrund, wird sie kurz nach vorn geholt.")
            }

            Section {
                Picker("Einfügen als", selection: $model.insertMode) {
                    ForEach(AppModel.InsertMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                Toggle("Danach Enter drücken", isOn: $model.pressReturnAfterInsert)
            } header: {
                Text("Ausgabe")
            } footer: {
                Footnote("„Automatisch“ tippt in Terminals Zeichen für Zeichen und fügt überall sonst über die Zwischenablage ein — deren alter Inhalt kommt danach zurück. Enter ist praktisch, wenn der Text ein Befehl ist.")
            }
        }
        .formStyle(.grouped)
        .onAppear {
            model.refreshBindableApps()
            model.applyPushToTalk()
        }
    }
}

// MARK: - Modelle

struct ModelSettings: View {
    @EnvironmentObject private var model: AppModel
    @State private var pendingDelete: ModelSpec?

    var body: some View {
        Form {
            Section {
                ForEach(ModelSpec.all) { spec in
                    ModelSettingsRow(spec: spec) { pendingDelete = spec }
                }
            } footer: {
                Footnote("Gewichte CC-BY-4.0, Fermion Research, abgeleitet von NVIDIA parakeet-tdt-0.6b-v3. Nach dem Laden werden alle Dateien gegen die veröffentlichten Prüfsummen geprüft.")
            }

            Section {
                LabeledContent("Ablage") {
                    Button("Im Finder zeigen") { model.openModelFolder() }
                }
            }
        }
        .formStyle(.grouped)
        .confirmationDialog(
            "\(pendingDelete?.title ?? "") löschen?",
            isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
            presenting: pendingDelete
        ) { spec in
            Button("\(spec.megabytes) MB freigeben", role: .destructive) {
                Task { await model.deleteModel(spec) }
            }
        } message: { _ in
            Text("Du kannst das Modell jederzeit wieder laden.")
        }
    }
}

struct ModelSettingsRow: View {
    @EnvironmentObject private var model: AppModel
    let spec: ModelSpec
    let onDelete: () -> Void

    private var active: Bool { model.spec == spec }
    private var installed: Bool { model.isInstalled(spec) }
    private var downloading: Bool { model.downloadingID == spec.id }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(spec.title).fontWeight(.semibold)
                        if spec.recommended { Badge("Empfohlen", color: T.ember, fill: T.emberSoft) }
                        if active { Badge("Aktiv", color: T.signal, fill: T.signalSoft) }
                    }
                    Text("\(spec.detail) · \(spec.megabytes) MB")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 12)
                actions
            }
            if downloading {
                HStack(spacing: 10) {
                    ProgressView(value: model.downloadFraction)
                        .progressViewStyle(.linear)
                    Text(model.downloadLabel)
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .fixedSize()
                }
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private var actions: some View {
        if downloading {
            Button("Abbrechen") { model.cancelDownload() }
        } else if active {
            EmptyView()
        } else if installed {
            HStack(spacing: 6) {
                Button("Verwenden") { Task { await model.use(spec) } }
                    .disabled(!model.canSwitchModel)
                Button(role: .destructive, action: onDelete) {
                    Image(systemName: "trash")
                }
                .help("Löschen")
                .disabled(model.isDownloading)
            }
        } else {
            Button("Laden") { Task { await model.use(spec) } }
                .disabled(!model.canSwitchModel)
        }
    }
}

// MARK: - Daten

struct DataSettings: View {
    @EnvironmentObject private var model: AppModel
    @State private var confirmHistory = false
    @State private var confirmRecordings = false
    @State private var size = ""

    var body: some View {
        Form {
            Section {
                Toggle("Aufnahmen als WAV behalten", isOn: $model.keepRecordings)
                LabeledContent("Aufnahmen") {
                    HStack {
                        Text(size).foregroundStyle(.secondary).monospacedDigit()
                        Button("Zeigen") { model.openRecordings() }
                        Button("Löschen …") { confirmRecordings = true }
                    }
                }
            } footer: {
                Footnote("Die letzten \(AppModel.recordingsLimit) Aufnahmen bleiben erhalten, ältere werden automatisch entfernt. Alles liegt nur auf diesem Mac.")
            }

            Section {
                LabeledContent("Verlauf") {
                    HStack {
                        Text("\(model.history.count) Einträge").foregroundStyle(.secondary)
                        Button("Leeren …") { confirmHistory = true }
                            .disabled(model.history.isEmpty)
                    }
                }
                LabeledContent("Protokoll") {
                    Button("Öffnen") { model.openLog() }
                }
            } footer: {
                Footnote("Das Protokoll enthält Zeiten und Fehlermeldungen, nie den diktierten Text.")
            }
        }
        .formStyle(.grouped)
        .onAppear { size = model.recordingsSize }
        .confirmationDialog("Den ganzen Verlauf löschen?", isPresented: $confirmHistory) {
            Button("Verlauf löschen", role: .destructive) { model.clearHistory() }
        }
        .confirmationDialog("Alle gespeicherten Aufnahmen löschen?", isPresented: $confirmRecordings) {
            Button("Aufnahmen löschen", role: .destructive) {
                model.deleteRecordings()
                size = model.recordingsSize
            }
        }
    }
}
