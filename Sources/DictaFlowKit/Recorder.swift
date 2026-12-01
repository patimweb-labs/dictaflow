import AVFoundation
import CoreAudio
import Foundation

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

    private var engine: AVAudioEngine?
    private var converter: AVAudioConverter?
    private var collected: [Float] = []

    public static let sampleRate: Double = 16_000
    public static let levelWindow = 72
    /// Meter window. Speech sits around −35 … −12 dBFS on a normal input gain;
    /// a −62 … −2 dB scale leaves the top of the meter for actual peaks.
    public static let meterFloorDB: Float = -62
    public static let meterCeilingDB: Float = -2

    public init() {}

    public var isRecording: Bool { state == .recording }

    public func requestPermission() async -> Bool {
        await AVCaptureDevice.requestAccess(for: .audio)
    }

    /// - Parameter deviceID: the CoreAudio input to record from. `nil` keeps the system default.
    public func start(deviceID: AudioDeviceID? = nil) async throws {
        guard state != .recording else { return }
        guard await requestPermission() else {
            state = .denied
            throw RecorderError.permissionDenied
        }

        let engine = AVAudioEngine()
        let input = engine.inputNode

        if let deviceID, let unit = input.audioUnit {
            var device = deviceID
            AudioUnitSetProperty(
                unit,
                kAudioOutputUnitProperty_CurrentDevice,
                kAudioUnitScope_Global,
                0,
                &device,
                UInt32(MemoryLayout<AudioDeviceID>.size)
            )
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

        self.converter = converter
        collected = []
        collected.reserveCapacity(Int(Self.sampleRate * 60 * 5))
        level = 0
        seconds = 0

        input.installTap(onBus: 0, bufferSize: 2048, format: hardware) { [weak self] buffer, _ in
            guard let self else { return }
            let floats = Self.convert(buffer, with: converter, to: target)
            guard !floats.isEmpty else { return }
            let measured = Self.meterLevel(of: floats)
            Task { @MainActor in
                self.collected.append(contentsOf: floats)
                // Fast attack, slow release — that is what a level meter feels like.
                self.level = measured > self.level
                    ? self.level + (measured - self.level) * 0.45
                    : self.level + (measured - self.level) * 0.16
                self.seconds = Double(self.collected.count) / Self.sampleRate
            }
        }

        engine.prepare()
        try engine.start()
        self.engine = engine
        state = .recording
    }

    /// How many samples the current take holds, without copying them.
    public var sampleCount: Int { collected.count }

    /// The part of the current take from `index` on — what the live loop re-decodes.
    public func slice(from index: Int) -> [Float] {
        guard index >= 0, index < collected.count else { return [] }
        return Array(collected[index...])
    }

    /// Stops the capture and returns the whole take as 16 kHz mono Float32.
    @discardableResult
    public func stop() -> [Float] {
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        engine = nil
        converter = nil
        level = 0
        state = .idle
        return collected
    }

    public func cancel() {
        _ = stop()
        collected = []
        seconds = 0
    }

    /// RMS of the buffer mapped onto the meter window, so ordinary speech reaches the
    /// middle of the meter instead of sitting at the bottom as raw sample peaks do.
    static func meterLevel(of samples: [Float]) -> Float {
        guard !samples.isEmpty else { return 0 }
        var sum: Float = 0
        for value in samples { sum += value * value }
        let rms = (sum / Float(samples.count)).squareRoot()
        let db = 20 * log10(max(rms, 1e-7))
        let span = meterCeilingDB - meterFloorDB
        return max(0, min(1, (db - meterFloorDB) / span))
    }

    private static func convert(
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
        return Array(UnsafeBufferPointer(start: channel, count: Int(out.frameLength)))
    }
}

public enum RecorderError: LocalizedError {
    case permissionDenied
    case noInputDevice
    case converterUnavailable

    public var errorDescription: String? {
        switch self {
        case .permissionDenied:
            return "Kein Mikrofonzugriff. Systemeinstellungen › Datenschutz & Sicherheit › Mikrofon."
        case .noInputDevice:
            return "Kein Eingabegerät gefunden."
        case .converterUnavailable:
            return "Audioformat konnte nicht umgewandelt werden."
        }
    }
}
