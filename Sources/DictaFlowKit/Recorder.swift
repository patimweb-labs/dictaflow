@preconcurrency import AVFoundation
import CoreAudio
import Foundation

/// Sample store shared between the audio thread and the main actor.
///
/// The tap used to hop every buffer onto the main actor with `Task { … }`. Those tasks
/// are not guaranteed to run in order, and the ones still queued when a take stopped
/// were either lost (the last ~100 ms of a dictation) or landed in the next take.
/// Appending under a lock on the audio thread keeps the take whole and ordered; the
/// generation number makes a late buffer from a finished take a no-op.
final class SampleBuffer: @unchecked Sendable {
    private let lock = NSLock()
    private var samples: [Float] = []
    private var generation = 0

    /// Starts a new take and returns its generation.
    func reset(reserving capacity: Int) -> Int {
        lock.lock(); defer { lock.unlock() }
        generation += 1
        samples = []
        samples.reserveCapacity(capacity)
        return generation
    }

    /// Ends the take: later appends with the old generation are dropped.
    func close() -> [Float] {
        lock.lock(); defer { lock.unlock() }
        generation += 1
        return samples
    }

    func clear() {
        lock.lock(); defer { lock.unlock() }
        samples = []
    }

    /// Returns the new sample count, or nil when the take is no longer current.
    func append(_ values: [Float], generation expected: Int, limit: Int) -> Int? {
        lock.lock(); defer { lock.unlock() }
        guard expected == generation else { return nil }
        let room = max(0, limit - samples.count)
        if room < values.count {
            samples.append(contentsOf: values.prefix(room))
        } else {
            samples.append(contentsOf: values)
        }
        return samples.count
    }

    var count: Int {
        lock.lock(); defer { lock.unlock() }
        return samples.count
    }

    func slice(from index: Int) -> [Float] {
        lock.lock(); defer { lock.unlock() }
        guard index >= 0, index < samples.count else { return [] }
        return Array(samples[index...])
    }
}

/// Captures the microphone and hands back 16 kHz mono Float32 samples — the only
/// thing the Phonon runtime accepts.
@MainActor
public final class Recorder: ObservableObject {
    public enum State: Equatable {
        case idle
        case recording
        case denied
        case failed(String)
    }

    @Published public private(set) var state: State = .idle
    @Published public private(set) var level: Float = 0
    @Published public private(set) var seconds: Double = 0
    /// Set when the take ended on its own (device gone, length limit). The owner
    /// decides what to do with the audio that was captured up to then.
    @Published public private(set) var interruption: RecorderError?

    private var engine: AVAudioEngine?
    private var configObserver: NSObjectProtocol?
    private let buffer = SampleBuffer()

    nonisolated public static let sampleRate: Double = 16_000
    nonisolated public static let levelWindow = 72
    /// Hard ceiling for one take: 20 minutes is ~77 MB of Float32 — enough for any
    /// dictation, and it keeps a forgotten recording from eating the machine.
    nonisolated public static let maxSeconds: Double = 20 * 60
    /// Meter window. Speech sits around −35 … −12 dBFS on a normal input gain;
    /// a −62 … −2 dB scale leaves the top of the meter for actual peaks.
    nonisolated public static let meterFloorDB: Float = -62
    nonisolated public static let meterCeilingDB: Float = -2

    public init() {}

    public var isRecording: Bool { state == .recording }

    public static var permission: AVAuthorizationStatus {
        AVCaptureDevice.authorizationStatus(for: .audio)
    }

    public func requestPermission() async -> Bool {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return true
        case .denied, .restricted: return false
        default: return await AVCaptureDevice.requestAccess(for: .audio)
        }
    }

    /// - Parameter deviceID: the CoreAudio input to record from. `nil`, or a device
    ///   that has gone away since the list was built, keeps the system default.
    public func start(deviceID: AudioDeviceID? = nil) async throws {
        guard state != .recording else { return }
        interruption = nil
        guard await requestPermission() else {
            state = .denied
            throw RecorderError.permissionDenied
        }
        // The permission prompt suspends us; a second start may have won meanwhile.
        guard state != .recording else { return }

        let engine = AVAudioEngine()
        let input = engine.inputNode

        if let deviceID, AudioDevices.inputs().contains(where: { $0.id == deviceID }),
           let unit = input.audioUnit {
            var device = deviceID
            let status = AudioUnitSetProperty(
                unit,
                kAudioOutputUnitProperty_CurrentDevice,
                kAudioUnitScope_Global,
                0,
                &device,
                UInt32(MemoryLayout<AudioDeviceID>.size)
            )
            if status != noErr {
                AppLog.write("recorder: could not select device \(deviceID) (\(status)), using default")
            }
        }

        let hardware = input.outputFormat(forBus: 0)
        guard hardware.sampleRate > 0, hardware.channelCount > 0 else { throw RecorderError.noInputDevice }
        guard
            let target = AVAudioFormat(
                commonFormat: .pcmFormatFloat32,
                sampleRate: Self.sampleRate,
                channels: 1,
                interleaved: false
            ),
            let converter = AVAudioConverter(from: hardware, to: target)
        else { throw RecorderError.converterUnavailable }

        let limit = Int(Self.sampleRate * Self.maxSeconds)
        let generation = buffer.reset(reserving: Int(Self.sampleRate * 60))
        let store = buffer
        level = 0
        seconds = 0

        input.installTap(onBus: 0, bufferSize: 2048, format: hardware) { [weak self] pcm, _ in
            let floats = Self.convert(pcm, with: converter, to: target)
            guard !floats.isEmpty,
                  let count = store.append(floats, generation: generation, limit: limit) else { return }
            let measured = Self.meterLevel(of: floats)
            let full = count >= limit
            DispatchQueue.main.async {
                guard let self, self.state == .recording else { return }
                // Fast attack, slow release — that is what a level meter feels like.
                self.level = measured > self.level
                    ? self.level + (measured - self.level) * 0.45
                    : self.level + (measured - self.level) * 0.16
                self.seconds = Double(count) / Self.sampleRate
                if full, self.interruption == nil {
                    AppLog.write("recorder: length limit reached")
                    self.interruption = .tooLong
                }
            }
        }

        // Unplugging the microphone (or AirPods switching profile) reconfigures the
        // engine and silently stops it. Without this the take would just freeze.
        configObserver = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.state == .recording, self.interruption == nil else { return }
                AppLog.write("recorder: audio configuration changed during a take")
                self.interruption = .deviceChanged
            }
        }

        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: 0)
            _ = buffer.close()
            removeObserver()
            AppLog.write("recorder: engine start failed \(error.localizedDescription)")
            throw RecorderError.startFailed(error.localizedDescription)
        }
        self.engine = engine
        state = .recording
    }

    /// How many samples the current take holds, without copying them.
    public var sampleCount: Int { buffer.count }

    /// The part of the current take from `index` on — what the live loop re-decodes.
    public func slice(from index: Int) -> [Float] {
        buffer.slice(from: index)
    }

    /// Stops the capture and returns the whole take as 16 kHz mono Float32.
    @discardableResult
    public func stop() -> [Float] {
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
        removeObserver()
        let samples = buffer.close()
        level = 0
        if state == .recording { state = .idle }
        return samples
    }

    public func cancel() {
        _ = stop()
        buffer.clear()
        seconds = 0
    }

    private func removeObserver() {
        if let configObserver { NotificationCenter.default.removeObserver(configObserver) }
        configObserver = nil
    }

    /// RMS of the buffer mapped onto the meter window, so ordinary speech reaches the
    /// middle of the meter instead of sitting at the bottom as raw sample peaks do.
    nonisolated static func meterLevel(of samples: [Float]) -> Float {
        guard !samples.isEmpty else { return 0 }
        var sum: Float = 0
        for value in samples { sum += value * value }
        let rms = (sum / Float(samples.count)).squareRoot()
        let db = 20 * log10(max(rms, 1e-7))
        let span = meterCeilingDB - meterFloorDB
        return max(0, min(1, (db - meterFloorDB) / span))
    }

    nonisolated private static func convert(
        _ buffer: AVAudioPCMBuffer,
        with converter: AVAudioConverter,
        to target: AVAudioFormat
    ) -> [Float] {
        let ratio = target.sampleRate / buffer.format.sampleRate
        let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 1024
        guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { return [] }
        var consumed = false
        var error: NSError?
        converter.convert(to: out, error: &error) { _, status in
            if consumed {
                status.pointee = .noDataNow
                return nil
            }
            consumed = true
            status.pointee = .haveData
            return buffer
        }
        guard error == nil, let channel = out.floatChannelData?[0], out.frameLength > 0 else { return [] }
        // A dead or muted interface can deliver NaN/Inf; the model must never see them.
        return UnsafeBufferPointer(start: channel, count: Int(out.frameLength)).map {
            $0.isFinite ? $0 : 0
        }
    }
}

public enum RecorderError: LocalizedError, Equatable {
    case permissionDenied
    case noInputDevice
    case converterUnavailable
    case startFailed(String)
    case deviceChanged
    case tooLong

    public var errorDescription: String? {
        switch self {
        case .permissionDenied:
            return "Kein Mikrofonzugriff. Erlaube DictaFlow in den Systemeinstellungen › Datenschutz & Sicherheit › Mikrofon."
        case .noInputDevice:
            return "Kein Mikrofon gefunden. Schließ eins an oder wähle ein anderes Eingabegerät."
        case .converterUnavailable:
            return "Das Audioformat des Mikrofons wird nicht unterstützt."
        case .startFailed(let detail):
            return "Das Mikrofon ließ sich nicht starten (\(detail))."
        case .deviceChanged:
            return "Das Mikrofon hat sich während der Aufnahme geändert. Die Aufnahme bis hierhin wurde übernommen."
        case .tooLong:
            return "Aufnahme nach 20 Minuten beendet."
        }
    }
}
