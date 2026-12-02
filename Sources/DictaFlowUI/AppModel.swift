import SwiftUI
import AppKit
import AVFoundation
import Combine
import ServiceManagement
import DictaFlowKit

public struct TranscriptionStats: Equatable {
    public var audioSeconds: Double
    public var decodeMilliseconds: Double
    public var factor: Double
    public var windows: Int
}

public enum ScreenState: Equatable {
    case nomodel
    case preparing
    case ready
    case recording
    case transcribing
    case done
}

/// A problem the user has to see, with the one action that most likely fixes it.
public struct Problem: Equatable, Identifiable {
    public enum Action: Equatable {
        case microphoneSettings
        case accessibilitySettings
        case retryLoad
        case reinstallModel
        case retryDownload
    }

    public let id = UUID()
    public let message: String
    public let action: Action?

    public var actionTitle: String? {
        switch action {
        case .microphoneSettings, .accessibilitySettings: return "Einstellungen öffnen"
        case .retryLoad: return "Erneut laden"
        case .reinstallModel: return "Modell neu laden"
        case .retryDownload: return "Erneut versuchen"
        case nil: return nil
        }
    }

    public static func == (lhs: Problem, rhs: Problem) -> Bool {
        lhs.message == rhs.message && lhs.action == rhs.action
    }
}

@MainActor
public final class AppModel: ObservableObject {
    @Published public var modelStatus: ModelStatus = .absent
    @Published public var engineState: EngineState = .unloaded
    @Published public var loadElapsed = 0
    @Published public var downloadFraction: Double = 0
    @Published public var downloadSpeed: Double = 0
    /// The model a running download belongs to — not necessarily `spec`.
    @Published public var downloadingID: String?
    @Published public var statusLine = ""
    @Published public var transcript = ""
    @Published public var stats: TranscriptionStats?
    @Published public var isTranscribing = false
    @Published public var isEditing = false {
        didSet { if oldValue, !isEditing { commitEdit() } }
    }
    @Published public var problem: Problem?
    @Published public var toast: String?
    @Published public var levels = [Float](repeating: 0, count: Recorder.levelWindow)
    @Published public var elapsed: Double = 0
    @Published public var isLive = false
    /// Bumped when models appear or disappear on disk, so menus re-read the store.
    @Published public private(set) var catalogRevision = 0

    @Published public var pttEnabled: Bool = false {
        didSet {
            UserDefaults.standard.set(pttEnabled, forKey: "pttEnabled")
            applyPushToTalk()
        }
    }
    @Published public var pttKey: TriggerKey = .rightOption {
        didSet {
            UserDefaults.standard.set(pttKey.rawValue, forKey: "pttKey")
            applyPushToTalk()
        }
    }
    @Published public var pttHeld = false
    @Published public var pressReturnAfterInsert: Bool =
        UserDefaults.standard.bool(forKey: "pressReturnAfterInsert") {
        didSet { UserDefaults.standard.set(pressReturnAfterInsert, forKey: "pressReturnAfterInsert") }
    }
    /// Optional binding: send every dictation into this app instead of whatever
    /// happens to have focus when the key is released.
    @Published public var targetBundleID: String? =
        UserDefaults.standard.string(forKey: "targetBundleID") {
        didSet { UserDefaults.standard.set(targetBundleID, forKey: "targetBundleID") }
    }
    @Published public var bindableApps: [BindableApp] = []
    /// Give the focus back to the app the user was in before we pulled the bound
    /// target forward. Without it, dictating from another app yanks you away.
    @Published public var returnFocusAfterInsert: Bool =
        UserDefaults.standard.object(forKey: "returnFocusAfterInsert") as? Bool ?? true {
        didSet { UserDefaults.standard.set(returnFocusAfterInsert, forKey: "returnFocusAfterInsert") }
    }
    /// Keep each take as a WAV next to the history. Off: audio only lives in memory.
    @Published public var keepRecordings: Bool =
        UserDefaults.standard.object(forKey: "keepRecordings") as? Bool ?? true {
        didSet { UserDefaults.standard.set(keepRecordings, forKey: "keepRecordings") }
    }
    @Published public var showHUD: Bool =
        UserDefaults.standard.object(forKey: "showHUD") as? Bool ?? true {
        didSet { UserDefaults.standard.set(showHUD, forKey: "showHUD") }
    }
    @Published public var launchAtLogin: Bool = SMAppService.mainApp.status == .enabled {
        didSet {
            guard launchAtLogin != (SMAppService.mainApp.status == .enabled) else { return }
            do {
                if launchAtLogin {
                    try SMAppService.mainApp.register()
                } else {
                    try SMAppService.mainApp.unregister()
                }
            } catch {
                AppLog.write("login item: \(error.localizedDescription)")
                report("Anmeldeobjekt ließ sich nicht ändern: \(error.localizedDescription)")
                launchAtLogin = SMAppService.mainApp.status == .enabled
            }
        }
    }

    public struct BindableApp: Identifiable, Hashable, Sendable {
        public var id: String { bundleID }
        public let bundleID: String
        public let name: String
    }

    public func refreshBindableApps() {
        let own = Bundle.main.bundleIdentifier
        var seen = Set<String>()
        var apps = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { app -> BindableApp? in
                guard let bundleID = app.bundleIdentifier, bundleID != own else { return nil }
                guard seen.insert(bundleID).inserted else { return nil }
                guard let name = app.localizedName else { return nil }
                return BindableApp(bundleID: bundleID, name: name)
            }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        // A bound app that is not running right now must stay selectable, or the
        // picker shows an empty selection and silently drops the binding.
        if let targetBundleID, !apps.contains(where: { $0.bundleID == targetBundleID }) {
            let name = NSWorkspace.shared.urlForApplication(withBundleIdentifier: targetBundleID)
                .map { FileManager.default.displayName(atPath: $0.path).replacingOccurrences(of: ".app", with: "") }
                ?? targetBundleID
            apps.insert(BindableApp(bundleID: targetBundleID, name: name), at: 0)
        }
        bindableApps = apps
    }

    @Published public var insertMode: InsertMode = InsertMode(
        rawValue: UserDefaults.standard.string(forKey: "insertMode") ?? ""
    ) ?? .auto {
        didSet { UserDefaults.standard.set(insertMode.rawValue, forKey: "insertMode") }
    }
    /// Which app the words will land in — resolved when the key goes down.
    @Published public var pttTarget: String?
    @Published public var accessibilityTrusted = PushToTalk.isTrusted
    @Published public var history: [HistoryItem] = []
    @Published public var devices: [AudioInputDevice] = []
    @Published public var isDragTarget = false
    @Published public var languageID: String {
        didSet { UserDefaults.standard.set(languageID, forKey: "languageID") }
    }
    @Published public var inputDeviceUID: String? {
        didSet { UserDefaults.standard.set(inputDeviceUID, forKey: "inputDeviceUID") }
    }
    /// The history entry the transcript belongs to, so an edit lands in the right one.
    @Published public var currentHistoryID: UUID?

    /// The model in use. Every entry in the catalogue shares the same layout, so
    /// switching is a reload — the engine does not know which one it got.
    @Published public var spec: ModelSpec {
        didSet { UserDefaults.standard.set(spec.id, forKey: "modelID") }
    }
    public let recorder = Recorder()

    private let store = ModelStore()
    private let engine = SpeechEngine()
    private let pushToTalk = PushToTalk()
    public let hud = DictationHUD()
    private var didPrepare = false
    private var cancellables: Set<AnyCancellable> = []
    private var takeLevels: [Float] = []
    private var previewOverride: ScreenState?
    private var trustTimer: Timer?
    private var liveTask: Task<Void, Never>?
    private var liveSegmentStart = 0
    private var liveCommitted = ""
    private var quietTicks = 0
    /// Identifies one take. Anything async that finishes for an older take is dropped.
    private var take = 0
    private var pttPressedAt: Date?
    private var keyUpTicks = 0
    private var loadTask: Task<Void, Never>?

    /// How often the growing segment is re-decoded while recording.
    private let liveInterval: UInt64 = 500_000_000
    /// A pause this long (in ticks) closes the segment and fixes its text.
    private let commitAfterQuietTicks = 3
    /// Without a pause, words older than this are fixed anyway, so the re-decoded
    /// segment stays short during long uninterrupted speech.
    private let maxLiveSegmentSeconds = 18.0
    /// Shorter than this, a push-to-talk press is a slip or a shortcut, not a take.
    private let minimumHold: TimeInterval = 0.3
    private var lastTick: (fraction: Double, at: Date)?

    public enum InsertMode: String, CaseIterable, Identifiable, Sendable {
        case auto, paste, typing
        public var id: String { rawValue }
        public var title: String {
            switch self {
            case .auto: return "Automatisch"
            case .paste: return "Einfügen"
            case .typing: return "Tippen"
            }
        }
    }

    public struct HistoryItem: Identifiable, Equatable, Codable {
        public var id = UUID()
        public var text: String
        public var seconds: Double
        public var factor: Double
        public var date: Date
        public var spark: [Float]
    }

    public init() {
        spec = ModelSpec.named(UserDefaults.standard.string(forKey: "modelID") ?? "") ?? .multilingual
        languageID = UserDefaults.standard.string(forKey: "languageID") ?? "de"
        inputDeviceUID = UserDefaults.standard.string(forKey: "inputDeviceUID")
        pttEnabled = UserDefaults.standard.bool(forKey: "pttEnabled")
        pttKey = TriggerKey(rawValue: UserDefaults.standard.string(forKey: "pttKey") ?? "")
            ?? .rightOption
        FontBook.register()
        recorder.$level
            .sink { [weak self] level in
                guard let self else { return }
                self.levels.removeFirst()
                self.levels.append(level)
                if self.recorder.isRecording { self.takeLevels.append(level) }
            }
            .store(in: &cancellables)
        recorder.$seconds
            .sink { [weak self] value in self?.elapsed = value }
            .store(in: &cancellables)
        recorder.$interruption
            .compactMap { $0 }
            .sink { [weak self] reason in
                Task { @MainActor in await self?.recordingInterrupted(reason) }
            }
            .store(in: &cancellables)
        // Forward the recorder's state: `screen` reads it, and SwiftUI only redraws
        // for changes of this object.
        recorder.$state
            .sink { [weak self] _ in self?.objectWillChange.send() }
            .store(in: &cancellables)

        loadHistory()

        pushToTalk.onPress = { [weak self] in
            Task { @MainActor in await self?.pushToTalkPressed() }
        }
        pushToTalk.onRelease = { [weak self] in
            Task { @MainActor in await self?.pushToTalkReleased() }
        }
        pushToTalk.onCancel = { [weak self] reason in
            Task { @MainActor in self?.pushToTalkCancelled(reason) }
        }
        // macOS updates the trust answer for a running process, but not always at the
        // same moment the switch is flipped — poll while the permission is missing.
        trustTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, self.pttEnabled else { return }
                if PushToTalk.isTrusted != self.accessibilityTrusted {
                    self.applyPushToTalk()
                    if self.accessibilityTrusted { self.showToast("Bedienungshilfen aktiv") }
                }
            }
        }
        NotificationCenter.default.addObserver(
            forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            // Key-up events that happened during sleep are gone for good.
            MainActor.assumeIsolated {
                guard let self, self.pttHeld else { return }
                AppLog.write("ptt: woke with the key held, releasing")
                self.pushToTalk.reset()
                Task { await self.pushToTalkReleased() }
            }
        }
        applyPushToTalk()
    }

    // MARK: - Problems

    /// Shows a problem in the window's banner and keeps it in the log.
    public func report(_ message: String, action: Problem.Action? = nil) {
        problem = Problem(message: message, action: action)
        AppLog.write("problem: \(message)")
    }

    public func report(_ error: Error) {
        switch error {
        case RecorderError.permissionDenied:
            report(error.localizedDescription, action: .microphoneSettings)
        default:
            report(error.localizedDescription)
        }
    }

    public func dismissProblem() { problem = nil }

    public func resolve(_ action: Problem.Action) {
        problem = nil
        switch action {
        case .microphoneSettings:
            NSWorkspace.shared.open(
                URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!
            )
        case .accessibilitySettings:
            requestAccessibility()
        case .retryLoad:
            Task { await loadEngine() }
        case .reinstallModel:
            Task { await reinstall(spec) }
        case .retryDownload:
            Task { await downloadModel() }
        }
    }

    // MARK: - Push to talk

    /// Re-reads the Accessibility state and installs or removes the key monitor.
    public func applyPushToTalk() {
        let trusted = PushToTalk.isTrusted
        let shouldArm = pttEnabled && trusted
        let key = pttKey
        accessibilityTrusted = trusted

        // Monitor work is deferred one runloop turn: this method is called from
        // SwiftUI button actions, and removing an NSEvent monitor while AppKit is
        // still dispatching the very event that triggered the action crashes the app.
        DispatchQueue.main.async { [pushToTalk] in
            if shouldArm {
                pushToTalk.start(key: key)
                AppLog.write("ptt: armed on \(key.title)")
            } else {
                pushToTalk.stop()
                if !trusted, UserDefaults.standard.bool(forKey: "pttEnabled") {
                    AppLog.write("ptt: enabled but Accessibility is not granted")
                }
            }
        }
    }

    private func pushToTalkCancelled(_ reason: PushToTalk.CancelReason) {
        guard pttHeld else { return }
        pttHeld = false
        pttPressedAt = nil
        take += 1
        stopLiveLoop()
        recorder.cancel()
        transcript = ""
        hud.hide()
        if reason == .escape { showToast("Aufnahme verworfen") }
        AppLog.write("ptt: cancelled (\(reason == .escape ? "esc" : "shortcut"))")
    }

    public func requestAccessibility() {
        PushToTalk.requestTrust()
        PushToTalk.openAccessibilitySettings()
    }

    /// Restarts the app in place — macOS often only re-answers the trust question to a
    /// freshly launched process.
    public func relaunch() {
        let url = Bundle.main.bundleURL
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: url, configuration: configuration) { _, _ in
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }

    private func pushToTalkPressed() async {
        guard pttEnabled, !pttHeld, !recorder.isRecording, !isTranscribing else { return }
        guard engineState == .ready else {
            showToast(modelStatus.isReady ? "Modell lädt noch …" : "Noch kein Modell geladen")
            return
        }
        pttHeld = true
        pttPressedAt = Date()
        keyUpTicks = 0
        take += 1
        let myTake = take
        resetTake()
        let bound = boundApplication()
        let front = NSWorkspace.shared.frontmostApplication
        pttTarget = bound?.localizedName ?? front?.localizedName ?? "App"
        do {
            try await recorder.start(deviceID: selectedDevice?.id)
            // Released (or cancelled) while the microphone was still starting up —
            // the permission prompt alone can take seconds.
            guard pttHeld, take == myTake else {
                recorder.cancel()
                AppLog.write("ptt: released before the microphone was ready")
                return
            }
            isLive = true
            startLiveLoop()
            if showHUD {
                // Not for a tap or a shortcut: those end within a few hundred ms and
                // would only make the card flash.
                Task { [weak self] in
                    try? await Task.sleep(nanoseconds: 250_000_000)
                    guard let self, self.pttHeld, self.take == myTake else { return }
                    self.hud.show(model: self)
                }
            }
            AppLog.write("ptt: recording started, target \(pttTarget ?? "?")")
        } catch {
            pttHeld = false
            report(error)
        }
    }

    private func pushToTalkReleased() async {
        guard pttHeld else { return }
        pttHeld = false
        let heldFor = pttPressedAt.map { Date().timeIntervalSince($0) } ?? 1
        pttPressedAt = nil
        stopLiveLoop()
        take += 1
        let myTake = take
        let samples = recorder.stop()
        guard heldFor >= minimumHold, samples.count > 4_800 else {
            // A tap, not a take. Nothing to say about it.
            transcript = ""
            hud.hide()
            return
        }
        isTranscribing = true
        defer {
            if take == myTake {
                isTranscribing = false
                hud.hide()
            }
        }
        let result: TranscriptionResult
        do {
            result = try await engine.transcribe(samples: samples, model: spec)
        } catch {
            report(error)
            return
        }
        guard take == myTake else { return }
        finish(result: result, wall: result.decodeSeconds)
        storeAudio(samples)
        deliver(result.text)
    }

    /// Puts the finished text into the target app, off the main thread.
    private func deliver(_ text: String) {
        // A bound app always wins; otherwise it is wherever the focus is now.
        let previouslyActive = NSWorkspace.shared.frontmostApplication
        let destination = boundApplication() ?? previouslyActive
        if destination?.processIdentifier == ProcessInfo.processInfo.processIdentifier {
            showToast("DictaFlow hat den Fokus — Text steht im Fenster")
            return
        }
        guard !text.isEmpty else {
            showToast("Nichts verstanden")
            return
        }
        guard PushToTalk.isTrusted else {
            report("Ohne Bedienungshilfen kann DictaFlow nichts einfügen. Der Text steht im Fenster.",
                   action: .accessibilitySettings)
            return
        }
        let typing = insertMode == .typing
            || (insertMode == .auto && PushToTalk.prefersTyping(bundleID: destination?.bundleIdentifier))
        let target = destination?.localizedName ?? "die aktive App"
        let sendReturn = pressReturnAfterInsert
        let giveBackFocus = returnFocusAfterInsert
        // Typing posts events plus small sleeps per chunk — never on the main
        // thread, or the window freezes while the text is being delivered.
        Task.detached(priority: .userInitiated) { [weak self] in
            // A bound app must really be in front before anything is typed —
            // otherwise the text lands in whatever the user is looking at.
            if let destination {
                let front = NSWorkspace.shared.frontmostApplication
                if front?.processIdentifier != destination.processIdentifier {
                    let ok = PushToTalk.activateAndWait(destination)
                    AppLog.write("ptt: activate \(target) -> \(ok ? "ok" : "timeout"), front is \(PushToTalk.frontmostDescription)")
                    if !ok {
                        await self?.showToast("\(target) kam nicht nach vorn — Text steht im Fenster")
                        return
                    }
                }
            }
            if typing {
                PushToTalk.type(text, settle: 0.05)
                AppLog.write("ptt: typed \(text.count) chars, front is \(PushToTalk.frontmostDescription)")
            } else {
                PushToTalk.insert(text)
                AppLog.write("ptt: pasted, front is \(PushToTalk.frontmostDescription)")
            }
            if sendReturn {
                // Paste needs a moment before Return, typed text is already there.
                PushToTalk.pressReturn(after: typing ? 0.12 : 0.3)
            }
            // Hand the focus back to where the user was working, but only if we
            // took it away in the first place.
            if giveBackFocus,
               let restore = previouslyActive,
               let destination,
               restore.processIdentifier != destination.processIdentifier,
               restore.processIdentifier != ProcessInfo.processInfo.processIdentifier {
                usleep(150_000)  // let the app finish processing before we leave
                _ = PushToTalk.activateAndWait(restore, timeout: 1.0)
            }
            await self?.showToast("In \(target) eingefügt")
        }
    }

    /// The take ended without the user: device unplugged or length limit.
    private func recordingInterrupted(_ reason: RecorderError) async {
        guard recorder.isRecording else { return }
        report(reason.localizedDescription)
        if pttHeld {
            pushToTalk.reset()
            await pushToTalkReleased()
        } else {
            await stopAndTranscribe()
        }
    }

    // MARK: - State

    public var screen: ScreenState {
        if let previewOverride { return previewOverride }
        if !modelStatus.isReady { return .nomodel }
        if engineState != .ready { return .preparing }
        if recorder.isRecording { return .recording }
        if isTranscribing { return .transcribing }
        if !transcript.isEmpty { return .done }
        return .ready
    }

    public var isBusy: Bool {
        recorder.isRecording || isTranscribing || pttHeld
    }

    public var engineFailure: String? {
        if case .failed(let message) = engineState { return message }
        return nil
    }

    public var language: SpokenLanguage {
        SpokenLanguage.named(languageID) ?? SpokenLanguage.all[1]
    }

    public var selectedDevice: AudioInputDevice? {
        devices.first { $0.uid == inputDeviceUID }
            ?? devices.first { $0.id == AudioDevices.defaultInputID() }
            ?? devices.first
    }

    public var secondsString: String {
        let total = Int(elapsed)
        return String(format: "%02d:%02d", total / 60, total % 60)
    }

    public var downloadLabel: String {
        let target = downloadingID.flatMap(ModelSpec.named) ?? spec
        let totalMB = Double(target.downloadBytes) / 1_000_000
        let done = downloadFraction * totalMB
        var text = String(format: "%.0f / %.0f MB", done, totalMB)
        if downloadSpeed > 0.05 {
            text += " · " + de(downloadSpeed, 1) + " MB/s"
        }
        return text
    }

    // MARK: - Lifecycle

    public func prepare() async {
        guard !didPrepare else { return }
        didPrepare = true
        refreshDevices()
        pruneRecordings()
        if store.isInstalled(spec) {
            modelStatus = .ready
            await loadEngine()
        } else {
            modelStatus = .absent
            statusLine = "Modell noch nicht geladen"
        }
    }

    public func refreshDevices() {
        devices = AudioDevices.inputs()
        // A remembered device that is gone stays remembered: it is picked again as
        // soon as it is plugged back in. Until then `selectedDevice` falls back.
        if inputDeviceUID == nil { inputDeviceUID = AudioDevices.defaultInput()?.uid }
        AppLog.write("inputs: \(devices.map { $0.name }.joined(separator: ", "))")
    }

    /// Models that are on disk right now.
    public var installedModels: [ModelSpec] {
        _ = catalogRevision
        return ModelSpec.all.filter { store.isInstalled($0) }
    }

    public func isInstalled(_ model: ModelSpec) -> Bool {
        _ = catalogRevision
        return store.isInstalled(model)
    }

    public var isDownloading: Bool { downloadingID != nil }

    /// Switching is locked while something holds the engine or the network.
    public var canSwitchModel: Bool {
        !isBusy && !isDownloading && !isLoadingEngine
    }

    public var isLoadingEngine: Bool {
        if case .preparing = engineState { return true }
        return false
    }

    /// Switches the active model and loads it, downloading it first when missing.
    public func use(_ model: ModelSpec) async {
        guard model != spec else { return }
        guard canSwitchModel else {
            showToast("Erst die laufende Aufnahme oder den Download beenden")
            return
        }
        spec = model
        problem = nil
        if store.isInstalled(model) {
            modelStatus = .ready
            await loadEngine()
        } else {
            // The onboarding takes over: progress, cancel, and the way back to a model
            // that is already on disk.
            modelStatus = .absent
            await downloadModel()
        }
    }

    public func deleteModel(_ model: ModelSpec) async {
        guard model != spec else {
            report("Das aktive Modell lässt sich nicht löschen. Erst ein anderes wählen.")
            return
        }
        do {
            try await store.remove(model)
            AppLog.write("model removed: \(model.id)")
            showToast("\(model.title) gelöscht")
        } catch {
            report("\(model.title) ließ sich nicht löschen: \(error.localizedDescription)")
        }
        catalogRevision += 1
    }

    /// Throws the bundle away and downloads it again — the fix for a damaged model.
    public func reinstall(_ model: ModelSpec) async {
        await engine.unload()
        engineState = .unloaded
        do { try await store.remove(model) } catch {
            report("Modell ließ sich nicht löschen: \(error.localizedDescription)")
            return
        }
        catalogRevision += 1
        modelStatus = .absent
        if model == spec { await downloadModel() }
    }

    public func cancelDownload() {
        guard let id = downloadingID, let model = ModelSpec.named(id) else { return }
        Task { await store.cancel(model) }
    }

    public func downloadModel() async {
        let model = spec
        guard downloadingID == nil else { return }
        problem = nil
        downloadFraction = 0
        downloadSpeed = 0
        lastTick = nil
        downloadingID = model.id
        modelStatus = .downloading(0)
        defer {
            downloadingID = nil
            catalogRevision += 1
        }
        do {
            _ = try await store.install(model) { [weak self] status in
                Task { @MainActor in
                    guard let self, self.downloadingID == model.id else { return }
                    self.apply(status)
                }
            }
            AppLog.write("download complete: \(model.id)")
            guard spec == model else { return }
            modelStatus = .ready
            downloadingID = nil
            await loadEngine()
        } catch ModelStoreError.cancelled {
            AppLog.write("download cancelled: \(model.id)")
            modelStatus = .absent
            showToast("Download abgebrochen")
        } catch {
            modelStatus = .failed(error.localizedDescription)
            AppLog.write("download failed: \(error.localizedDescription)")
        }
    }

    private func apply(_ status: ModelStatus) {
        // `.ready` arrives through the return of `install`; the callback may race it.
        if case .ready = status { return }
        modelStatus = status
        switch status {
        case .downloading(let fraction):
            let now = Date()
            if let lastTick, now.timeIntervalSince(lastTick.at) > 0.5 {
                let delta = max(0, fraction - lastTick.fraction)
                let target = downloadingID.flatMap(ModelSpec.named) ?? spec
                let mbytes = delta * Double(target.downloadBytes) / 1_000_000
                let instant = mbytes / now.timeIntervalSince(lastTick.at)
                // Smoothed: the raw value jumps with every file boundary.
                downloadSpeed = downloadSpeed == 0 ? instant : downloadSpeed * 0.7 + instant * 0.3
                self.lastTick = (fraction, now)
            } else if lastTick == nil {
                lastTick = (fraction, now)
            }
            downloadFraction = fraction
            statusLine = "Modell wird geladen …"
        case .verifying:
            statusLine = "Prüfsummen werden geprüft …"
        case .failed(let message):
            statusLine = message
        case .absent:
            statusLine = "Kein Modell"
        case .ready:
            break
        }
    }

    public func loadEngine() async {
        guard modelStatus.isReady else { return }
        if let loadTask {
            await loadTask.value
            if engineState == .ready { return }
        }
        let task = Task { await self.performLoad() }
        loadTask = task
        await task.value
        loadTask = nil
    }

    private func performLoad() async {
        let model = spec
        problem = nil
        engineState = .preparing("Modell wird geladen …")
        statusLine = "Modell wird geladen …"
        let started = Date()
        loadElapsed = 0
        let ticker = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.loadElapsed = Int(Date().timeIntervalSince(started)) }
        }
        defer { ticker.invalidate() }
        AppLog.write("engine load started: \(model.id)")
        do {
            // A bundle from an older build, or one cut off during verification, is
            // checked once before Core ML gets to see it.
            if !store.isVerified(model) {
                statusLine = "Prüfsummen werden geprüft …"
                try await store.verifyInstalled(model)
            }
            try await engine.load(model: model) { [weak self] line in
                Task { @MainActor in self?.statusLine = line }
            }
            guard spec == model else { return }
            engineState = .ready
            statusLine = "Bereit · \(model.title)"
            AppLog.write("engine ready after \(Int(Date().timeIntervalSince(started))) s")
        } catch let error as ModelStoreError {
            catalogRevision += 1
            // The onboarding shows the failure with its two ways out; no second banner.
            engineState = .failed(error.localizedDescription)
            modelStatus = store.isInstalled(model) ? .ready : .absent
            AppLog.write("model check failed: \(error.localizedDescription)")
        } catch {
            engineState = .failed(error.localizedDescription)
            AppLog.write("engine load failed: \(error.localizedDescription)")
        }
    }

    // MARK: - Recording

    public func toggleRecording() async {
        if recorder.isRecording {
            guard !pttHeld else { return }
            await stopAndTranscribe()
            return
        }
        guard engineState == .ready, !isTranscribing, !pttHeld else { return }
        problem = nil
        take += 1
        let myTake = take
        resetTake()
        do {
            try await recorder.start(deviceID: selectedDevice?.id)
            guard take == myTake else { recorder.cancel(); return }
            isLive = true
            startLiveLoop()
        } catch {
            report(error)
        }
    }

    private func resetTake() {
        isEditing = false
        currentHistoryID = nil
        transcript = ""
        stats = nil
        takeLevels = []
        liveCommitted = ""
        liveSegmentStart = 0
        quietTicks = 0
    }

    // MARK: - Live dictation

    private func startLiveLoop() {
        liveTask?.cancel()
        let myTake = take
        liveTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: self?.liveInterval ?? 500_000_000)
                guard let self, !Task.isCancelled, self.take == myTake else { return }
                await self.liveTick(take: myTake)
            }
        }
    }

    /// Re-decodes the audio since the last committed segment and shows the result.
    /// The ANE reads a few seconds in milliseconds, so this runs every half second
    /// and the text appears word for word while speaking.
    private func liveTick(take myTake: Int) async {
        guard recorder.isRecording else { return }
        if pttHeld { checkKeyStillDown() }
        let total = recorder.sampleCount
        // Wait for at least ~0.2 s of new audio before asking the model again.
        guard total - liveSegmentStart > 3_200 else { return }
        let segmentStart = liveSegmentStart
        let segment = recorder.slice(from: segmentStart)
        do {
            let result = try await engine.transcribe(samples: segment, model: spec)
            // The take may have ended while the engine was busy: the final decode owns
            // the transcript from then on.
            guard take == myTake, isLive else { return }
            let text = result.text.trimmingCharacters(in: .whitespacesAndNewlines)
            transcript = join(liveCommitted, text)

            let seconds = Double(segment.count) / Recorder.sampleRate
            if recorder.level < 0.08 {
                quietTicks += 1
                // A second and a half of silence: fix this segment and start a new one,
                // so long dictation stays cheap and the finished words stop moving.
                if quietTicks >= commitAfterQuietTicks {
                    liveCommitted = join(liveCommitted, text)
                    liveSegmentStart = segmentStart + segment.count
                    quietTicks = 0
                }
            } else {
                quietTicks = 0
                if seconds > maxLiveSegmentSeconds {
                    commitOlderWords(result, segmentStart: segmentStart, segmentSeconds: seconds)
                }
            }
        } catch {
            AppLog.write("live tick failed: \(error.localizedDescription)")
        }
    }

    /// No pause for a long time: fix every word that ended more than two seconds ago,
    /// so the next tick decodes only the tail.
    private func commitOlderWords(_ result: TranscriptionResult, segmentStart: Int, segmentSeconds: Double) {
        let cutoff = segmentSeconds - 2.0
        let settled = result.words.filter { $0.end <= cutoff }
        guard let last = settled.last else { return }
        let text = settled.map(\.text).joined(separator: " ")
            .replacingOccurrences(of: " ,", with: ",")
            .replacingOccurrences(of: " .", with: ".")
        liveCommitted = join(liveCommitted, text.trimmingCharacters(in: .whitespaces))
        liveSegmentStart = segmentStart + Int(last.end * Recorder.sampleRate)
    }

    /// The release event can get lost (sleep, a secure-input field, an app switch at
    /// the wrong moment). Two ticks in a row with the key physically up end the take.
    private func checkKeyStillDown() {
        if pttKey.isPhysicallyDown {
            keyUpTicks = 0
            return
        }
        keyUpTicks += 1
        if keyUpTicks >= 2 {
            AppLog.write("ptt: key is up but no release arrived, finishing the take")
            pushToTalk.reset()
            Task { await pushToTalkReleased() }
        }
    }

    private func stopLiveLoop() {
        liveTask?.cancel()
        liveTask = nil
        isLive = false
        liveCommitted = ""
        liveSegmentStart = 0
        quietTicks = 0
    }

    /// Sends a fixed string through the exact same delivery path as a dictation —
    /// so a failing terminal can be debugged without speaking.
    public func sendTestInsertion() {
        guard PushToTalk.isTrusted else {
            report("Für den Test braucht DictaFlow die Bedienungshilfen.", action: .accessibilitySettings)
            return
        }
        let text = "DictaFlow Testtext 1234"
        guard let destination = boundApplication() else {
            // Without a bound app the test would type into DictaFlow itself. Give the
            // user three seconds to click into the app they want to test.
            showToast("In 3 s wird ins aktive Fenster getippt — jetzt dorthin klicken")
            let typingMode = insertMode
            Task.detached(priority: .userInitiated) {
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                let front = NSWorkspace.shared.frontmostApplication
                guard front?.processIdentifier != ProcessInfo.processInfo.processIdentifier else {
                    AppLog.write("ptt: test skipped, DictaFlow still in front")
                    return
                }
                let typing = typingMode == .typing
                    || (typingMode == .auto && PushToTalk.prefersTyping(bundleID: front?.bundleIdentifier))
                if typing { PushToTalk.type(text, settle: 0.05) } else { PushToTalk.insert(text) }
                AppLog.write("ptt: test insertion -> \(PushToTalk.frontmostDescription)")
            }
            return
        }
        let typing = insertMode == .typing
            || (insertMode == .auto && PushToTalk.prefersTyping(bundleID: destination.bundleIdentifier))
        Task.detached(priority: .userInitiated) {
            if destination.processIdentifier != NSWorkspace.shared.frontmostApplication?.processIdentifier {
                let ok = PushToTalk.activateAndWait(destination)
                AppLog.write("ptt: test activate -> \(ok ? "ok" : "timeout")")
                guard ok else { return }
            }
            if typing {
                PushToTalk.type(text, settle: 0.05)
            } else {
                PushToTalk.insert(text)
            }
            AppLog.write("ptt: test insertion (\(typing ? "typing" : "paste")) -> \(PushToTalk.frontmostDescription)")
        }
    }

    private func boundApplication() -> NSRunningApplication? {
        guard let targetBundleID, !targetBundleID.isEmpty else { return nil }
        let app = NSRunningApplication.runningApplications(withBundleIdentifier: targetBundleID).first
        if app == nil {
            AppLog.write("ptt: bound app \(targetBundleID) is not running, using focus instead")
        }
        return app
    }

    private func join(_ a: String, _ b: String) -> String {
        if a.isEmpty { return b }
        if b.isEmpty { return a }
        return a + " " + b
    }

    public func stopAndTranscribe() async {
        guard recorder.isRecording else { return }
        stopLiveLoop()
        take += 1
        let myTake = take
        let samples = recorder.stop()
        guard samples.count > 4_800 else {
            transcript = ""
            showToast("Zu kurz — nichts aufgenommen")
            return
        }
        isTranscribing = true
        defer { if take == myTake { isTranscribing = false } }
        let started = Date()
        do {
            let result = try await engine.transcribe(samples: samples, model: spec)
            guard take == myTake else { return }
            let wall = Date().timeIntervalSince(started)
            finish(result: result, wall: wall)
            storeAudio(samples)
            if result.text.isEmpty { showToast("Nichts verstanden") }
        } catch {
            report(error)
        }
    }

    public func transcribeFile(_ url: URL) async {
        guard engineState == .ready else {
            report("Das Modell ist noch nicht geladen.")
            return
        }
        guard !isBusy else {
            showToast("Erst die laufende Aufnahme beenden")
            return
        }
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        take += 1
        let myTake = take
        resetTake()
        isTranscribing = true
        defer { if take == myTake { isTranscribing = false } }
        do {
            let result = try await engine.transcribe(file: url, model: spec)
            guard take == myTake else { return }
            finish(result: result, wall: result.decodeSeconds)
            if result.text.isEmpty { showToast("In der Datei war nichts zu verstehen") }
        } catch {
            report("„\(url.lastPathComponent)“ ließ sich nicht lesen. Unterstützt werden gängige Audioformate wie WAV, M4A, MP3 und FLAC.")
            AppLog.write("file transcription failed: \(error.localizedDescription)")
        }
    }

    private func finish(result: TranscriptionResult, wall: Double) {
        transcript = result.text
        let factor = result.audioSeconds / max(wall, 0.001)
        stats = TranscriptionStats(
            audioSeconds: result.audioSeconds,
            decodeMilliseconds: result.decodeSeconds * 1000,
            factor: factor,
            windows: result.windows
        )
        guard !result.text.isEmpty else { return }
        let spark = Array(takeLevels.suffix(12))
        let item = HistoryItem(
            text: result.text,
            seconds: result.audioSeconds,
            factor: factor,
            date: Date(),
            spark: spark.isEmpty ? Array(levels.suffix(12)) : spark
        )
        history.insert(item, at: 0)
        currentHistoryID = item.id
        if history.count > Self.historyLimit { history.removeLast(history.count - Self.historyLimit) }
        saveHistory()
        AppLog.write(String(
            format: "transcribed %.1fs audio in %.0f ms (%.0f×), %d windows",
            result.audioSeconds, result.decodeSeconds * 1000, factor, result.windows
        ))
    }

    /// Hand edits go back into the history entry they came from.
    private func commitEdit() {
        let text = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let id = currentHistoryID,
              let index = history.firstIndex(where: { $0.id == id }) else { return }
        if text.isEmpty {
            transcript = history[index].text
            return
        }
        guard history[index].text != text else { return }
        history[index].text = text
        saveHistory()
    }

    // MARK: - Persistence

    static let historyLimit = 30
    static let recordingsLimit = 50

    private var historyURL: URL {
        ModelPaths.support.appendingPathComponent("history.json")
    }

    private func loadHistory() {
        guard let data = try? Data(contentsOf: historyURL) else { return }
        do {
            history = try JSONDecoder().decode([HistoryItem].self, from: data)
            AppLog.write("history: \(history.count) entries loaded")
        } catch {
            // Keep the broken file instead of overwriting it with an empty list on the
            // next save — whatever is in there might still be worth rescuing.
            let backup = historyURL.deletingPathExtension()
                .appendingPathExtension("broken-\(Int(Date().timeIntervalSince1970)).json")
            try? FileManager.default.moveItem(at: historyURL, to: backup)
            AppLog.write("history unreadable, moved to \(backup.lastPathComponent): \(error)")
        }
    }

    /// True for the dev entry points (`--capture`, `--activate-test`). They start a
    /// second instance of the same app, which would otherwise write its empty history
    /// over the real one — measured: five entries in, zero out.
    private static var isThrowawayInstance: Bool {
        let args = CommandLine.arguments
        return args.contains("--capture") || args.contains("--activate-test")
            || args.contains("--snapshot") || args.contains("--capture-settings")
    }

    private func saveHistory() {
        if Self.isThrowawayInstance || previewOverride != nil { return }
        do {
            let data = try JSONEncoder().encode(history)
            try data.write(to: historyURL, options: .atomic)
        } catch {
            AppLog.write("history save failed: \(error.localizedDescription)")
        }
    }

    public func removeHistory(_ id: UUID) {
        history.removeAll { $0.id == id }
        if currentHistoryID == id {
            currentHistoryID = nil
            transcript = ""
            stats = nil
            isEditing = false
        }
        saveHistory()
    }

    public func clearHistory() {
        history.removeAll()
        currentHistoryID = nil
        saveHistory()
    }

    public func selectHistory(_ item: HistoryItem) {
        guard !isBusy else { return }
        isEditing = false
        transcript = item.text
        currentHistoryID = item.id
        stats = TranscriptionStats(
            audioSeconds: item.seconds,
            decodeMilliseconds: 0,
            factor: item.factor,
            windows: 1
        )
    }

    public func copy(_ item: HistoryItem) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(item.text, forType: .string)
        showToast("In die Zwischenablage kopiert")
    }

    private func storeAudio(_ samples: [Float]) {
        guard keepRecordings, !Self.isThrowawayInstance else { return }
        let stamp = ISO8601DateFormatter().string(from: Date()).replacingOccurrences(of: ":", with: "-")
        let url = ModelPaths.recordings().appendingPathComponent("aufnahme-\(stamp).wav")
        // A long take is tens of megabytes; writing it must not stall the window.
        Task.detached(priority: .utility) { [weak self] in
            do {
                try WAVWriter.write(samples: samples, sampleRate: Recorder.sampleRate, to: url)
            } catch {
                AppLog.write("recording not saved: \(error.localizedDescription)")
            }
            await self?.pruneRecordings()
        }
    }

    /// Keeps the newest recordings only — every take used to stay forever.
    private func pruneRecordings() {
        let fm = FileManager.default
        let dir = ModelPaths.recordings()
        guard let files = try? fm.contentsOfDirectory(
            at: dir, includingPropertiesForKeys: [.creationDateKey], options: .skipsHiddenFiles
        ) else { return }
        let wavs = files.filter { $0.pathExtension == "wav" }
            .sorted {
                let a = (try? $0.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? .distantPast
                let b = (try? $1.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? .distantPast
                return a > b
            }
        for old in wavs.dropFirst(Self.recordingsLimit) { try? fm.removeItem(at: old) }
    }

    public func deleteRecordings() {
        let dir = ModelPaths.recordings()
        let files = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        for file in files where file.pathExtension == "wav" { try? FileManager.default.removeItem(at: file) }
        showToast("Aufnahmen gelöscht")
    }

    public var recordingsSize: String {
        let dir = ModelPaths.recordings()
        let files = (try? FileManager.default.contentsOfDirectory(
            at: dir, includingPropertiesForKeys: [.fileSizeKey]
        )) ?? []
        let bytes = files.reduce(Int64(0)) {
            $0 + Int64((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        return ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }

    // MARK: - Actions

    public func copyTranscript() {
        guard !transcript.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(transcript, forType: .string)
        showToast("In die Zwischenablage kopiert")
    }

    public func saveTranscript() {
        guard !transcript.isEmpty else { return }
        let panel = NSSavePanel()
        let stamp = Date().formatted(.iso8601.year().month().day())
        panel.nameFieldStringValue = "Transkript \(stamp).txt"
        panel.allowedContentTypes = [.plainText]
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try (transcript + "\n").write(to: url, atomically: true, encoding: .utf8)
            showToast("Gesichert")
        } catch {
            report("Speichern fehlgeschlagen: \(error.localizedDescription)")
        }
    }

    public func showToast(_ text: String) {
        toast = text
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 2_200_000_000)
            if self?.toast == text { self?.toast = nil }
        }
    }

    public func openRecordings() { NSWorkspace.shared.open(ModelPaths.recordings()) }

    public func openModelFolder() {
        NSWorkspace.shared.open(ModelPaths.support.appendingPathComponent("Models", isDirectory: true))
    }

    public func openLog() { NSWorkspace.shared.open(AppLog.url) }

    // MARK: - Preview support

    public enum PreviewState {
        case nomodel, downloading, preparing, ready, recording, live, transcribing, done, failed
    }

    public init(preview: PreviewState) {
        spec = .multilingual
        FontBook.register()
        languageID = "de"
        inputDeviceUID = nil
        devices = [
            .init(id: 1, uid: "builtin", name: "MacBook Pro Mikrofon"),
            .init(id: 2, uid: "airpods", name: "AirPods Pro"),
        ]
        switch preview {
        case .nomodel:
            modelStatus = .absent
        case .downloading:
            modelStatus = .downloading(0.42)
            downloadingID = spec.id
            downloadFraction = 0.42
            downloadSpeed = 41.6
        case .preparing:
            modelStatus = .ready
            engineState = .preparing("Kompiliert")
            loadElapsed = 47
        case .failed:
            modelStatus = .ready
            engineState = .failed("Core ML: model could not be compiled")
        case .ready:
            modelStatus = .ready
            engineState = .ready
            problem = Problem(message: "Kein Mikrofonzugriff. Erlaube DictaFlow in den Systemeinstellungen › Datenschutz & Sicherheit › Mikrofon.", action: .microphoneSettings)
        case .recording:
            modelStatus = .ready
            engineState = .ready
            previewOverride = .recording
            elapsed = 12.4
            levels = (0..<Recorder.levelWindow).map { index in
                let t = Double(index) / 9.5
                return Float(max(0.03, abs(sin(t) * sin(t * 0.37 + 1)) * 0.9))
            }
        case .live:
            modelStatus = .ready
            engineState = .ready
            previewOverride = .recording
            isLive = true
            elapsed = 8.2
            transcript = "Liebe Frau Albrecht, vielen Dank für Ihre schnelle Rück"
            levels = (0..<Recorder.levelWindow).map { index in
                Float(min(0.9, 0.2 + 0.5 * abs(sin(Double(index) * 0.29))))
            }
        case .transcribing:
            modelStatus = .ready
            engineState = .ready
            isTranscribing = true
            previewOverride = .transcribing
            levels = levels.enumerated().map { index, _ in
                Float(0.15 + 0.6 * abs(sin(Double(index) * 0.4) * sin(Double(index) * 0.13)))
            }
        case .done:
            modelStatus = .ready
            engineState = .ready
            previewOverride = .done
            elapsed = 12.4
            transcript = AppModel.sampleText
            stats = TranscriptionStats(audioSeconds: 12.4, decodeMilliseconds: 168, factor: 68, windows: 1)
            levels = levels.enumerated().map { index, _ in
                Float(0.2 + 0.5 * abs(sin(Double(index) * 0.31)))
            }
            toast = "In die Zwischenablage kopiert"
        }
        history = AppModel.sampleHistory
        if preview == .done { currentHistoryID = history.first?.id }
    }

    public static let sampleText = """
    Liebe Frau Albrecht,

    vielen Dank für Ihre schnelle Rückmeldung. Wie besprochen schicke ich Ihnen die überarbeitete Fassung bis Freitag. Die offenen Punkte zur Gliederung klären wir am besten in einem kurzen Telefonat Anfang nächster Woche.

    Herzliche Grüße
    """

    public static let sampleHistory: [HistoryItem] = [
        .init(text: "Notiz für das Teammeeting: Release auf Donnerstag verschieben, QA braucht noch zwei Tage für die Regressionstests.",
              seconds: 14, factor: 71, date: Date(), spark: [0.2, 0.6, 0.9, 0.4, 0.7, 0.3, 0.8, 0.5, 0.6, 0.2, 0.7, 0.4]),
        .init(text: "Einkaufsliste: Hafermilch, Espresso, Zitronen, Basilikum und Backpapier.",
              seconds: 6, factor: 64, date: Date().addingTimeInterval(-7200), spark: [0.5, 0.3, 0.8, 0.6, 0.2, 0.9, 0.4, 0.7, 0.3, 0.6, 0.5, 0.2]),
        .init(text: "Idee für den Blogpost – warum lokale Spracherkennung auf dem Mac endlich schnell genug ist.",
              seconds: 9, factor: 69, date: Date().addingTimeInterval(-7700), spark: [0.3, 0.7, 0.4, 0.8, 0.5, 0.2, 0.6, 0.9, 0.3, 0.5, 0.7, 0.4]),
        .init(text: "Rückruf bei der Werkstatt wegen des Termins am Mittwoch.",
              seconds: 4, factor: 58, date: Date().addingTimeInterval(-86400), spark: [0.4, 0.6, 0.3, 0.7, 0.5, 0.8, 0.2, 0.6, 0.4, 0.7, 0.3, 0.5]),
    ]
}

public func de(_ value: Double, _ digits: Int = 1) -> String {
    String(format: "%.\(digits)f", value).replacingOccurrences(of: ".", with: ",")
}
