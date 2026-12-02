import Foundation

/// A plain append-only log at ~/Library/Logs/DictaFlow.log. The app is launched
/// with `open`, so stdout goes nowhere useful; this is what tells us afterwards
/// how long a load or a transcription actually took.
///
/// Writes come from the main thread, the audio thread and detached tasks, so they go
/// through one serial queue. The file is rotated at 2 MB (one `.1` generation kept),
/// so a machine that dictates all day does not grow an unbounded log.
public enum AppLog {
    public static let url: URL = {
        let base = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
        let logs = base.appendingPathComponent("Logs", isDirectory: true)
        try? FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        return logs.appendingPathComponent("DictaFlow.log")
    }()

    private static let queue = DispatchQueue(label: "dictaflow.log")
    private static let maxBytes: UInt64 = 2_000_000

    private static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HH:mm:ss"
        return f
    }()

    public static func write(_ message: String) {
        let now = Date()
        queue.async {
            let line = "[\(formatter.string(from: now))] \(message)\n"
            guard let data = line.data(using: .utf8) else { return }
            rotateIfNeeded()
            if let handle = try? FileHandle(forWritingTo: url) {
                defer { try? handle.close() }
                _ = try? handle.seekToEnd()
                try? handle.write(contentsOf: data)
            } else {
                try? data.write(to: url)
            }
            FileHandle.standardError.write(data)
        }
    }

    private static func rotateIfNeeded() {
        let fm = FileManager.default
        guard let size = (try? fm.attributesOfItem(atPath: url.path))?[.size] as? UInt64,
              size > maxBytes else { return }
        let old = url.appendingPathExtension("1")
        try? fm.removeItem(at: old)
        try? fm.moveItem(at: url, to: old)
    }
}
