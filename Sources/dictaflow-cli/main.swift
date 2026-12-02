import Foundation
import DictaFlowKit

/// `dictaflow-cli --install <model-id>` downloads a catalogue entry through the same
/// store the app uses — a way to prove a model works before shipping it as an option.
func installModel(id: String) async {
    guard let spec = ModelSpec.named(id) else {
        let known = ModelSpec.all.map { $0.id }.joined(separator: ", ")
        print("unknown model \(id); known: \(known)")
        exit(2)
    }
    print("installing \(spec.title) -> \(ModelPaths.bundle(for: spec).path)")
    let store = ModelStore()
    final class LastLine: @unchecked Sendable { var value = "" }
    let last = LastLine()
    do {
        _ = try await store.install(spec) { status in
            let line: String
            switch status {
            case .downloading(let fraction):
                line = "download \(Int(fraction * 100)) %"
            case .verifying: line = "verifying"
            case .ready: line = "ready"
            case .absent: line = "absent"
            case .failed(let message): line = "failed: \(message)"
            }
            if line != last.value { print(line); last.value = line }
        }
        print("done: \(ModelPaths.bundle(for: spec).path)")
    } catch {
        print("failed: \(error.localizedDescription)")
        exit(1)
    }
}

import PhononCoreML

// usage:
//   dictaflow-cli <model-dir> <audio> [audio ...]     transcribe files
//   dictaflow-cli --live <model-dir> <audio>          simulate the app's live loop

let args = CommandLine.arguments
if let index = args.firstIndex(of: "--install"), args.count > index + 1 {
    await installModel(id: args[index + 1])
    exit(0)
}
var rest = Array(args.dropFirst())
let liveMode = rest.first == "--live"
if liveMode { rest.removeFirst() }
guard rest.count >= 2 else {
    FileHandle.standardError.write(Data("usage: dictaflow-cli [--live] <model-dir> <audio> [...]\n".utf8))
    exit(2)
}
rest.removeFirst() // model dir comes from ModelPaths

let spec = ModelSpec.multilingual
let engine = SpeechEngine()

do {
    let started = Date()
    try await engine.load(model: spec) { line in
        FileHandle.standardError.write(Data(("[load] " + line + "\n").utf8))
    }
    FileHandle.standardError.write(Data("[load] bereit in \(String(format: "%.1f", Date().timeIntervalSince(started))) s\n".utf8))

    if liveMode {
        let url = URL(fileURLWithPath: rest[0])
        let source = try FileSource(url: url)
        let total = source.count
        FileHandle.standardError.write(Data("[live] \(url.lastPathComponent), \(String(format: "%.1f", Double(total) / 16000)) s Audio\n".utf8))
        var collected: [Float] = []
        var index = 0
        let committed = ""
        let segmentStart = 0
        while index < total {
            let n = min(8_000, total - index)   // the app's 0.5 s tick
            collected.append(contentsOf: try source.read(index..<(index + n)))
            index += n
            let segment = Array(collected[segmentStart...])
            let begin = Date()
            let result = try await engine.transcribe(samples: segment, model: spec)
            let ms = Int(Date().timeIntervalSince(begin) * 1000)
            let text = result.text.trimmingCharacters(in: .whitespacesAndNewlines)
            print(String(format: "%5.1f s +%3d ms | %@%@",
                         Double(index) / 16000, ms,
                         committed.isEmpty ? "" : committed + " ",
                         text))
        }
    } else {
        for path in rest {
            let url = URL(fileURLWithPath: path)
            let begin = Date()
            let result = try await engine.transcribe(file: url, model: spec)
            let wall = Date().timeIntervalSince(begin)
            print(result.text)
            FileHandle.standardError.write(Data(String(
                format: "[stats] %@ audio %.1f s, decode %.2f s, wall %.2f s (%.0f×), windows %d\n",
                url.lastPathComponent, result.audioSeconds, result.decodeSeconds, wall,
                result.audioSeconds / max(wall, 0.001), result.windows
            ).utf8))
        }
    }
} catch {
    FileHandle.standardError.write(Data("error: \(error.localizedDescription)\n".utf8))
    exit(1)
}
