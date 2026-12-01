import SwiftUI
import AppKit
import Combine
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

@MainActor
public final class AppModel: ObservableObject {
    @Published public var modelStatus: ModelStatus = .absent
    @Published public var engineState: EngineState = .unloaded
    @Published public var loadElapsed = 0
    @Published public var downloadFraction: Double = 0
    @Published public var downloadSpeed: Double = 0
    @Published public var statusLine = ""
    @Published public var transcript = ""
    @Published public var stats: TranscriptionStats?
    @Published public var isTranscribing = false
    @Published public var isEditing = false
    @Published public var errorText: String?
    @Published public var toast: String?
    @Published public var levels = [Float](repeating: 0, count: Recorder.levelWindow)
    @Published public var elapsed: Double = 0
    @Published public var isLive = false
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

    public struct BindableApp: Identifiable, Hashable, Sendable {
        public var id: String { bundleID }
        public let bundleID: String
        public let name: String
    }

    public func refreshBindableApps() {
        let own = Bundle.main.bundleIdentifier
        var seen = Set<String>()
        bindableApps = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { app -> BindableApp? in
                guard let bundleID = app.bundleIdentifier, bundleID != own else { return nil }
                guard seen.insert(bundleID).inserted else { return nil }
                guard let name = app.localizedName else { return nil }
                return BindableApp(bundleID: bundleID, name: name)
            }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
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
    private var pttTargetIsSelf = false
    private var trustTimer: Timer?
    private var liveTask: Task<Void, Never>?
    private var liveSegmentStart = 0
    private var liveCommitted = ""
    private var quietTicks = 0

    /// How often the growing segment is re-decoded while recording.
    private let liveInterval: UInt64 = 500_000_000
    /// A pause this long (in ticks) closes the segment and fixes its text.
    private let commitAfterQuietTicks = 3
    private var lastTick: (fraction: Double, at: Date)?

    public enum InsertMode: String, CaseIterable, Identifiable, Sendable {
        case auto, paste, typing
        public var id: String { rawValue }
        public var title: String {
            switch self {
            case .auto: return "Automatisch"
            case .paste: return "⌘V"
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

        loadHistory()

        pushToTalk.onPress = { [weak self] in
            Task { @MainActor in await self?.pushToTalkPressed() }
        }
        pushToTalk.onRelease = { [weak self] in
            Task { @MainActor in await self?.pushToTalkReleased() }
        }
        pushToTalk.onCancel = { [weak self] in
            Task { @MainActor in self?.pushToTalkCancelled() }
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
        applyPushToTalk()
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

    private func pushToTalkCancelled() {
        guard pttHeld else { return }
        pttHeld = false
        stopLiveLoop()
        recorder.cancel()
        hud.hide()
        showToast("Aufnahme verworfen")
        AppLog.write("ptt: cancelled")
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
        guard pttEnabled, !recorder.isRecording, !isTranscribing else { return }
        guard engineState == .ready else {
            showToast("Modell ist noch nicht geladen")
            return
        }
        pttHeld = true
        transcript = ""
        stats = nil
        isEditing = false
        liveCommitted = ""
        liveSegmentStart = 0
        quietTicks = 0
        takeLevels = []
        let bound = boundApplication()
        let front = NSWorkspace.shared.frontmostApplication
        pttTarget = bound?.localizedName ?? front?.localizedName ?? "App"
        pttTargetIsSelf = front?.processIdentifier == ProcessInfo.processInfo.processIdentifier
        do {
            try await recorder.start(deviceID: selectedDevice?.id)
            isLive = true
            startLiveLoop()
            hud.show(model: self)
            AppLog.write("ptt: recording started, target \(pttTarget ?? "?")")
        } catch {
            errorText = error.localizedDescription
            pttHeld = false
            AppLog.write("ptt: start failed \(error.localizedDescription)")
        }
    }

    private func pushToTalkReleased() async {
        guard pttHeld else { return }
        pttHeld = false
        stopLiveLoop()
        let samples = recorder.stop()
        guard samples.count > 800 else {
            hud.hide()
            return
        }
        isTranscribing = true
        do {
            let result = try await engine.transcribe(samples: samples, model: spec)
            finish(result: result, wall: result.decodeSeconds)
            _ = try? keepAudio(samples: samples)
            // A bound app always wins; otherwise it is wherever the focus is now.
            var front = NSWorkspace.shared.frontmostApplication
            let bound = boundApplication()
            let previouslyActive = front
            if let bound { front = bound }
            let isSelf = front?.processIdentifier == ProcessInfo.processInfo.processIdentifier
            if isSelf {
                showToast("DictaFlow hat den Fokus — Text steht im Fenster")
            } else if !result.text.isEmpty {
                let bundleID = front?.bundleIdentifier
                let typing = insertMode == .typing
                    || (insertMode == .auto && PushToTalk.prefersTyping(bundleID: bundleID))
                // Typing posts events plus small sleeps per chunk — never on the main
                // thread, or the window freezes while the text is being delivered.
                let text = result.text
                let target = front?.localizedName ?? "?"
                let sendReturn = pressReturnAfterInsert
                let destination = front
                let restore = previouslyActive
                let giveBackFocus = returnFocusAfterInsert
                Task.detached(priority: .userInitiated) {
                    // A bound app must really be in front before anything is typed —
                    // otherwise the text lands in whatever the user is looking at.
                    if let destination {
                        let front = NSWorkspace.shared.frontmostApplication
                        if front?.processIdentifier != destination.processIdentifier {
                            let ok = PushToTalk.activateAndWait(destination)
                            AppLog.write("ptt: activate \(target) -> \(ok ? "ok" : "timeout"), front is \(PushToTalk.frontmostDescription)")
                            if !ok {
                                AppLog.write("ptt: target not in front, nothing inserted")
                                await MainActor.run {
                                    self.showToast("\(target) kam nicht nach vorn — nichts eingefügt")
                                }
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
                        AppLog.write("ptt: sent Return")
                    }
                    // Hand the focus back to where the user was working, but only if we
                    // took it away in the first place.
                    if giveBackFocus,
                       let restore,
                       let destination,
                       restore.processIdentifier != destination.processIdentifier,
                       restore.processIdentifier != ProcessInfo.processInfo.processIdentifier {
                        usleep(150_000)  // let the app finish processing before we leave
                        _ = PushToTalk.activateAndWait(restore, timeout: 1.0)
                        AppLog.write("ptt: focus returned to \(restore.localizedName ?? "?")")
                    }
                    AppLog.write("ptt: delivery done, front is \(PushToTalk.frontmostDescription)")
                }
                showToast("In \(front?.localizedName ?? "die aktive App") eingefügt")
            }
            AppLog.write("ptt: inserted \(result.text.count) characters")
        } catch {
            errorText = error.localizedDescription
            AppLog.write("ptt: transcribe failed \(error.localizedDescription)")
        }
        isTranscribing = false
        hud.hide()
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

    public var language: SpokenLanguage {
        SpokenLanguage.named(languageID) ?? SpokenLanguage.all[1]
    }

    public var selectedDevice: AudioInputDevice? {
        devices.first { $0.uid == inputDeviceUID } ?? devices.first
    }

    public var secondsString: String {
        let total = Int(elapsed)
        return String(format: "%02d:%02d", total / 60, total % 60)
    }

    public var downloadLabel: String {
        let totalMB = Double(Int(Double(spec.downloadBytes) / 1_000_000))
        let done = downloadFraction * totalMB
        let total = totalMB
        var text = String(format: "%.0f / %.0f MB", done, total)
        if downloadSpeed > 0.05 {
            text += String(format: " · %.1f MB/s", downloadSpeed).replacingOccurrences(of: ".", with: ",")
        }
        return text
    }

    // MARK: - Lifecycle

    public func prepare() async {
        guard !didPrepare else { return }
        didPrepare = true
        refreshDevices()
        if await store.isInstalled(spec) {
            modelStatus = .ready
            statusLine = "Modell bereit"
            await loadEngine()
        } else {
            modelStatus = .absent
            statusLine = "Modell noch nicht geladen"
        }
    }

    public func refreshDevices() {
        devices = AudioDevices.inputs()
        if inputDeviceUID == nil { inputDeviceUID = AudioDevices.defaultInput()?.uid }
        AppLog.write("inputs: \(devices.map { $0.name }.joined(separator: ", "))")
    }

    /// Models that are on disk right now.
    public var installedModels: [ModelSpec] {
        ModelSpec.all.filter { store.isInstalled($0) }
    }

    public func isInstalled(_ model: ModelSpec) -> Bool {
        store.isInstalled(model)
    }

    /// Switches the active model and loads it, downloading it first when missing.
    public func use(_ model: ModelSpec) async {
        guard model != spec else { return }
        await stopForModelChange()
        spec = model
        if store.isInstalled(model) {
            modelStatus = .ready
            await loadEngine()
        } else {
            modelStatus = .absent
            statusLine = "Modell noch nicht geladen"
            await downloadModel()
        }
    }

    public func deleteModel(_ model: ModelSpec) async {
        guard model != spec else {
            errorText = "Das aktive Modell lässt sich nicht löschen. Erst ein anderes wählen."
            return
        }
        await store.remove(model)
        AppLog.write("model removed: \(model.id)")
        objectWillChange.send()
    }

    private func stopForModelChange() async {
        engineState = .preparing("Modellwechsel …")
        liveTask?.cancel()
        liveTask = nil
        recorder.stop()
    }

    public func downloadModel() async {
        errorText = nil
        downloadFraction = 0
        lastTick = nil
        do {
            _ = try await store.install(spec) { [weak self] status in
                Task { @MainActor in self?.apply(status) }
            }
            modelStatus = .ready
            await loadEngine()
        } catch {
            modelStatus = .failed(error.localizedDescription)
            errorText = error.localizedDescription
            AppLog.write("download failed: \(error.localizedDescription)")
        }
    }

    private func apply(_ status: ModelStatus) {
        modelStatus = status
        switch status {
        case .downloading(let fraction):
            let now = Date()
            if let lastTick, now.timeIntervalSince(lastTick.at) > 0.4 {
                let delta = fraction - lastTick.fraction
                let mbytes = delta * Double(spec.downloadBytes) / 1_000_000
                downloadSpeed = mbytes / now.timeIntervalSince(lastTick.at)
                self.lastTick = (fraction, now)
            } else if lastTick == nil {
                lastTick = (fraction, now)
            }
            downloadFraction = fraction
            statusLine = "Modell wird geladen …"
        case .verifying:
            statusLine = "Prüfsummen werden geprüft …"
        case .ready:
            statusLine = "Modell geladen"
        case .failed(let message):
            errorText = message
        case .absent:
            statusLine = "Kein Modell"
        }
    }

    public func loadEngine() async {
        guard modelStatus.isReady else { return }
        engineState = .preparing("Modell wird geladen …")
        statusLine = "Modell wird geladen …"
        let started = Date()
        loadElapsed = 0
        let ticker = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.loadElapsed = Int(Date().timeIntervalSince(started)) }
        }
        defer { ticker.invalidate() }
        AppLog.write("engine load started")
        do {
            try await engine.load(model: spec) { [weak self] line in
                Task { @MainActor in self?.statusLine = line }
            }
            engineState = .ready
            statusLine = "Bereit · \(spec.title)"
            AppLog.write("engine ready after \(Int(Date().timeIntervalSince(started))) s")
        } catch {
            engineState = .failed(error.localizedDescription)
            errorText = error.localizedDescription
            AppLog.write("engine load failed: \(error.localizedDescription)")
        }
    }

    // MARK: - Recording

    public func toggleRecording() async {
        if recorder.isRecording {
            await stopAndTranscribe()
            return
        }
        guard engineState == .ready else { return }
        errorText = nil
        transcript = ""
        stats = nil
        isEditing = false
        takeLevels = []
        liveCommitted = ""
        liveSegmentStart = 0
        quietTicks = 0
        do {
            try await recorder.start(deviceID: selectedDevice?.id)
            isLive = true
            startLiveLoop()
        } catch {
            errorText = error.localizedDescription
        }
    }

    // MARK: - Live dictation

    private func startLiveLoop() {
        liveTask?.cancel()
        liveTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: self?.liveInterval ?? 500_000_000)
                guard let self, !Task.isCancelled else { return }
                await self.liveTick()
            }
        }
    }

    /// Re-decodes the audio since the last committed segment and shows the result.
    /// The ANE reads a few seconds in milliseconds, so this runs every half second
    /// and the text appears word for word while speaking.
    private func liveTick() async {
        guard recorder.isRecording else { return }
        let total = recorder.sampleCount
        // Wait for at least ~0.2 s of new audio before asking the model again.
        guard total - liveSegmentStart > 3_200 else { return }
        let segment = recorder.slice(from: liveSegmentStart)
        do {
            let result = try await engine.transcribe(samples: segment, model: spec)
            let text = result.text.trimmingCharacters(in: .whitespacesAndNewlines)
            transcript = join(liveCommitted, text)

            if recorder.level < 0.08 {
                quietTicks += 1
                // A second and a half of silence: fix this segment and start a new one,
                // so long dictation stays cheap and the finished words stop moving.
                if quietTicks >= commitAfterQuietTicks {
                    liveCommitted = join(liveCommitted, text)
                    liveSegmentStart = total
                    quietTicks = 0
                }
            } else {
                quietTicks = 0
            }
        } catch {
            AppLog.write("live tick failed: \(error.localizedDescription)")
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
        let text = "DictaFlow Testtext 1234"
        let destination = boundApplication() ?? NSWorkspace.shared.frontmostApplication
        let typing = insertMode == .typing
            || (insertMode == .auto && PushToTalk.prefersTyping(bundleID: destination?.bundleIdentifier))
        Task.detached(priority: .userInitiated) {
            if let destination,
               destination.processIdentifier != NSWorkspace.shared.frontmostApplication?.processIdentifier {
                let ok = PushToTalk.activateAndWait(destination)
                AppLog.write("ptt: test activate -> \(ok ? "ok" : "timeout")")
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
        stopLiveLoop()
        let samples = recorder.stop()
        guard samples.count > 800 else { return }
        isTranscribing = true
        let started = Date()
        do {
            let result = try await engine.transcribe(samples: samples, model: spec)
            let wall = Date().timeIntervalSince(started)
            finish(result: result, wall: wall)
            _ = try? keepAudio(samples: samples)
        } catch {
            errorText = error.localizedDescription
        }
        isTranscribing = false
    }

    public func transcribeFile(_ url: URL) async {
        guard engineState == .ready else {
            errorText = "Das Modell ist noch nicht geladen."
            return
        }
        isTranscribing = true
        isEditing = false
        transcript = ""
        do {
            let result = try await engine.transcribe(file: url, model: spec)
            finish(result: result, wall: result.decodeSeconds)
        } catch {
            errorText = error.localizedDescription
        }
        isTranscribing = false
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
        let spark = Array(takeLevels.suffix(12))
        history.insert(
            HistoryItem(
                text: result.text,
                seconds: result.audioSeconds,
                factor: factor,
                date: Date(),
                spark: spark.isEmpty ? Array(levels.suffix(12)) : spark
            ),
            at: 0
        )
        if history.count > 30 { history.removeLast() }
        saveHistory()
        AppLog.write(String(
            format: "transcribed %.1fs audio in %.0f ms (%.0f×), %d windows",
            result.audioSeconds, result.decodeSeconds * 1000, factor, result.windows
        ))
    }

    // MARK: - Persistence

    private var historyURL: URL {
        ModelPaths.support.appendingPathComponent("history.json")
    }

    private func loadHistory() {
        guard let data = try? Data(contentsOf: historyURL),
              let items = try? JSONDecoder().decode([HistoryItem].self, from: data) else { return }
        history = items
        AppLog.write("history: \(items.count) entries loaded")
    }

    /// True for the dev entry points (`--capture`, `--activate-test`). They start a
    /// second instance of the same app, which would otherwise write its empty history
    /// over the real one — measured: five entries in, zero out.
    private static var isThrowawayInstance: Bool {
        let args = CommandLine.arguments
        return args.contains("--capture") || args.contains("--activate-test")
            || args.contains("--snapshot")
    }

    private func saveHistory() {
        if Self.isThrowawayInstance { return }
        guard let data = try? JSONEncoder().encode(history) else { return }
        try? data.write(to: historyURL, options: .atomic)
    }

    public func removeHistory(_ id: UUID) {
        history.removeAll { $0.id == id }
        saveHistory()
    }

    public func clearHistory() {
        history.removeAll()
        saveHistory()
    }

    public func selectHistory(_ item: HistoryItem) {
        transcript = item.text
        stats = TranscriptionStats(
            audioSeconds: item.seconds,
            decodeMilliseconds: 0,
            factor: item.factor,
            windows: 1
        )
        isEditing = false
    }

    @discardableResult
    private func keepAudio(samples: [Float]) throws -> URL? {
        let stamp = ISO8601DateFormatter().string(from: Date()).replacingOccurrences(of: ":", with: "-")
        let url = ModelPaths.recordings().appendingPathComponent("aufnahme-\(stamp).wav")
        try WAVWriter.write(samples: samples, sampleRate: Recorder.sampleRate, to: url)
        return url
    }

    // MARK: - Actions

    public func copyTranscript() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(transcript, forType: .string)
        showToast("In die Zwischenablage kopiert")
    }

    public func saveTranscript() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "transkript.txt"
        panel.allowedContentTypes = [.plainText]
        if panel.runModal() == .OK, let url = panel.url {
            try? (transcript + "\n").write(to: url, atomically: true, encoding: .utf8)
            showToast("Gesichert")
        }
    }

    public func showToast(_ text: String) {
        toast = text
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 1_600_000_000)
            if self?.toast == text { self?.toast = nil }
        }
    }

    public func openRecordings() { NSWorkspace.shared.open(ModelPaths.recordings()) }

    public func openModelFolder() { NSWorkspace.shared.open(ModelPaths.bundle(for: spec)) }

    // MARK: - Preview support

    public enum PreviewState {
        case nomodel, downloading, preparing, ready, recording, live, transcribing, done
    }

    public init(preview: PreviewState) {
        spec = .multilingual
        FontBook.register()
        languageID = "de"
        inputDeviceUID = nil
        devices = [
            .init(id: 1, uid: "builtin", name: "MacBook Pro Mikrofon"),
            .init(id: 2, uid: "airpods", name: "AirPods Pro von Patrick"),
        ]
        switch preview {
        case .nomodel:
            modelStatus = .absent
        case .downloading:
            modelStatus = .downloading(0.42)
            downloadFraction = 0.42
            downloadSpeed = 41.6
        case .preparing:
            modelStatus = .ready
            engineState = .preparing("Kompiliert")
            loadElapsed = 47
        case .ready:
            modelStatus = .ready
            engineState = .ready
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
        }
        history = AppModel.sampleHistory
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
