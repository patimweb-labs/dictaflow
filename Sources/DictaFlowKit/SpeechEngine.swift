import Foundation
import PhononCoreML

public enum EngineState: Equatable {
    case unloaded
    case preparing(String)
    case ready
    case failed(String)
}

public struct TranscriptionResult: Sendable {
    public let text: String
    public let audioSeconds: Double
    public let decodeSeconds: Double
    public let windows: Int
    public let words: [(text: String, start: Double, end: Double)]
    public let modelId: String
}

/// One long-lived Transcriber. Everything runs in-process on the Neural Engine —
/// no helper binary, no network, no Python.
public actor SpeechEngine {
    private var transcriber: Transcriber?
    private var loadedModel: String?

    public private(set) var state: EngineState = .unloaded

    public init() {}

    public var isReady: Bool { transcriber != nil }

    /// Loads the bundle. The very first load compiles the package for the ANE
    /// (tens of seconds per window); afterwards it takes about a second.
    /// Only the 35 s window is loaded eagerly — that is what dictation needs —
    /// the shorter and longer paths compile in the background afterwards.
    public func load(model: ModelSpec, progress: (@Sendable (String) -> Void)? = nil) throws {
        if loadedModel == model.id, transcriber != nil { return }
        let root = ModelPaths.bundle(for: model)
        progress?("Modell wird geladen …")
        var options = Transcriber.Options()
        options.computeUnits = .cpuAndNeuralEngine
        // One encoder window for everything: the 35 s function handles short utterances
        // and long files alike (measured identical to the four-window setup), and costs
        // one ANE compile instead of four.
        options.functions = [35]
        options.eagerFunctions = [35]
        options.loadOrder = [35]
        options.backgroundLoad = false
        if let limited = ProcessInfo.processInfo.environment["PHONON_WINDOWS"], !limited.isEmpty {
            let windows = limited.split(separator: ",").compactMap { Double($0) }
            options.functions = windows
            options.eagerFunctions = windows
            options.loadOrder = windows
            options.backgroundLoad = false
        }
        options.parallelLoad = false
        options.progress = { stage, value in
            if value > 0, value <= 1 {
                progress?("\(stage) · \(Int(value * 100)) %")
            } else {
                progress?(stage)
            }
        }
        do {
            let transcriber = try Transcriber(bundle: root, options: options)
            self.transcriber = transcriber
            self.loadedModel = model.id
            progress?("Warmlaufen …")
            transcriber.warm(seconds: 2.0)
            state = .ready
            AppLog.write("model ready: load \(transcriber.loadSeconds)s, compile \(transcriber.compileSeconds)s")
        } catch {
            state = .failed(error.localizedDescription)
            AppLog.write("model load failed: \(error.localizedDescription)")
            throw error
        }
    }

    public func transcribe(samples: [Float], model: ModelSpec) throws -> TranscriptionResult {
        guard let transcriber, loadedModel == model.id else {
            throw EngineError.notLoaded
        }
        let transcript = try transcriber.transcribe(samples)
        return TranscriptionResult(
            text: transcript.text.trimmingCharacters(in: .whitespacesAndNewlines),
            audioSeconds: transcript.audioSeconds,
            decodeSeconds: transcript.decodeSeconds,
            windows: transcript.windows,
            words: transcript.words.map { ($0.text, $0.start, $0.end) },
            modelId: model.id
        )
    }

    public func transcribe(file: URL, model: ModelSpec) throws -> TranscriptionResult {
        guard let transcriber, loadedModel == model.id else {
            throw EngineError.notLoaded
        }
        let transcript = try transcriber.transcribe(url: file)
        return TranscriptionResult(
            text: transcript.text.trimmingCharacters(in: .whitespacesAndNewlines),
            audioSeconds: transcript.audioSeconds,
            decodeSeconds: transcript.decodeSeconds,
            windows: transcript.windows,
            words: transcript.words.map { ($0.text, $0.start, $0.end) },
            modelId: model.id
        )
    }

    public func unload() {
        transcriber = nil
        loadedModel = nil
        state = .unloaded
    }
}

public enum EngineError: LocalizedError {
    case notLoaded
    case emptyRecording

    public var errorDescription: String? {
        switch self {
        case .notLoaded: return "Das Modell ist noch nicht geladen."
        case .emptyRecording: return "Die Aufnahme enthält kein Audio."
        }
    }
}

/// Minimal 16-bit mono WAV writer, so a take can be kept next to its transcript.
public enum WAVWriter {
    public static func write(samples: [Float], sampleRate: Double, to url: URL) throws {
        var data = Data()
        func append(_ string: String) { data.append(contentsOf: Array(string.utf8)) }
        func append32(_ value: UInt32) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
        func append16(_ value: UInt16) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }

        let bytesPerSample: UInt32 = 2
        let byteRate = UInt32(sampleRate) * bytesPerSample
        let dataBytes = UInt32(samples.count) * bytesPerSample

        append("RIFF"); append32(36 + dataBytes); append("WAVE")
        append("fmt "); append32(16); append16(1); append16(1)
        append32(UInt32(sampleRate)); append32(byteRate); append16(2); append16(16)
        append("data"); append32(dataBytes)
        var pcm = [Int16](repeating: 0, count: samples.count)
        for (index, value) in samples.enumerated() {
            pcm[index] = Int16(max(-1, min(1, value)) * 32_767)
        }
        pcm.withUnsafeBufferPointer { buffer in
            data.append(UnsafeRawPointer(buffer.baseAddress!).assumingMemoryBound(to: UInt8.self),
                        count: buffer.count * 2)
        }
        try data.write(to: url, options: .atomic)
    }
}
