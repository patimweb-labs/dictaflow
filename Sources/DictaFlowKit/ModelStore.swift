import Foundation
import CryptoKit

public enum ModelStoreError: LocalizedError {
    case downloadFailed(String, Int)
    case checksumMismatch(String)
    case missingFiles([String])
    case network(String)

    public var errorDescription: String? {
        switch self {
        case .downloadFailed(let file, let code):
            return "Download von \(file) fehlgeschlagen (HTTP \(code))."
        case .checksumMismatch(let file):
            return "Prüfsumme von \(file) stimmt nicht — Datei gelöscht, bitte erneut laden."
        case .missingFiles(let files):
            return "Modell unvollständig: \(files.joined(separator: ", "))"
        case .network(let message):
            return "Netzwerkfehler: \(message)"
        }
    }
}

public enum ModelPaths {
    public static var support: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("PhononDiktat", isDirectory: true)
        migrate(from: base, to: dir)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// The app used to be called Phonon Diktat. Its model is 346 MB on disk, so it is
    /// moved over instead of downloaded again. Runs at most once.
    private static func migrate(from base: URL, to dir: URL) {
        let fileManager = FileManager.default
        guard !fileManager.fileExists(atPath: dir.path) else { return }
        // The name went to DictaFlow and back; either folder may be the one on disk.
        let old = ["DictaFlow", "PhononDiktat"]
            .map { base.appendingPathComponent($0, isDirectory: true) }
            .first { fileManager.fileExists(atPath: $0.path) }
            ?? base.appendingPathComponent("DictaFlow", isDirectory: true)
        guard fileManager.fileExists(atPath: old.path) else { return }
        do {
            try fileManager.moveItem(at: old, to: dir)
            AppLog.write("migrated \(old.lastPathComponent) -> \(dir.lastPathComponent)")
        } catch {
            AppLog.write("migration failed: \(error.localizedDescription)")
        }
    }

    public static func bundle(for spec: ModelSpec) -> URL {
        let dir = support.appendingPathComponent("Models/\(spec.folder)", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    public static func recordings() -> URL {
        let dir = support.appendingPathComponent("Recordings", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }
}

public enum ModelStatus: Equatable {
    case absent
    case downloading(Double)
    case verifying
    case ready
    case failed(String)

    public var isReady: Bool { self == .ready }
}

/// Downloads the Core ML bundle once, reports real byte progress, checks every file
/// against the published SHA256SUMS and keeps it in Application Support. After that
/// the app never touches the network again.
public actor ModelStore {
    private var running: Task<URL, Error>?
    private let downloader = FileDownloader()

    public init() {}

    public nonisolated func isInstalled(_ spec: ModelSpec) -> Bool {
        let root = ModelPaths.bundle(for: spec)
        return spec.requiredFiles.allSatisfy {
            FileManager.default.fileExists(atPath: root.appendingPathComponent($0).path)
        }
    }

    /// Deletes a downloaded bundle. The 346 MB per model are worth reclaiming.
    public func remove(_ spec: ModelSpec) {
        let root = ModelPaths.bundle(for: spec)
        try? FileManager.default.removeItem(at: root)
    }

    public func install(
        _ spec: ModelSpec,
        progress: @escaping @Sendable (ModelStatus) -> Void
    ) async throws -> URL {
        let root = ModelPaths.bundle(for: spec)
        if isInstalled(spec) {
            progress(.ready)
            return root
        }
        if let running {
            return try await running.value
        }
        let task = Task<URL, Error> {
            try await self.download(spec, into: root, progress: progress)
            return root
        }
        running = task
        defer { running = nil }
        return try await task.value
    }

    private func download(
        _ spec: ModelSpec,
        into root: URL,
        progress: @escaping @Sendable (ModelStatus) -> Void
    ) async throws {
        let fm = FileManager.default
        try fm.createDirectory(at: root, withIntermediateDirectories: true)

        let total = spec.files.reduce(Int64(0)) { $0 + (spec.sizes[$1] ?? 0) }
        var completed: Int64 = 0
        progress(.downloading(0))

        for file in spec.files {
            let destination = root.appendingPathComponent(file)
            try fm.createDirectory(
                at: destination.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            let expected = spec.sizes[file] ?? 0

            if fm.fileExists(atPath: destination.path), expected > 0,
               let size = try? destination.resourceValues(forKeys: [.fileSizeKey]).fileSize,
               Int64(size) == expected {
                completed += expected
                if total > 0 { progress(.downloading(Double(completed) / Double(total))) }
                continue
            }

            let base = completed
            try? fm.removeItem(at: destination)
            do {
                try await downloader.download(spec.resolveURL(for: file), to: destination) { written, _ in
                    guard total > 0 else { return }
                    let fraction = Double(base + written) / Double(total)
                    progress(.downloading(min(1, fraction)))
                }
            } catch let error as ModelStoreError {
                throw error
            } catch {
                throw ModelStoreError.network(error.localizedDescription)
            }
            completed += expected
            if total > 0 { progress(.downloading(min(1, Double(completed) / Double(total)))) }
        }

        progress(.verifying)
        try verify(spec, root: root)
        progress(.ready)
    }

    private func verify(_ spec: ModelSpec, root: URL) throws {
        let sumsURL = root.appendingPathComponent("SHA256SUMS")
        guard let text = try? String(contentsOf: sumsURL, encoding: .utf8) else { return }
        var expected: [String: String] = [:]
        for line in text.split(separator: "\n") {
            let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
            guard parts.count == 2 else { continue }
            expected[parts[1].replacingOccurrences(of: "./", with: "")] = parts[0].lowercased()
        }
        for file in spec.files where file != "SHA256SUMS" {
            guard let want = expected[file] else { continue }
            let url = root.appendingPathComponent(file)
            guard FileManager.default.fileExists(atPath: url.path) else {
                throw ModelStoreError.missingFiles([file])
            }
            if try Self.sha256(of: url) != want {
                try? FileManager.default.removeItem(at: url)
                throw ModelStoreError.checksumMismatch(file)
            }
        }
        let missing = spec.requiredFiles.filter {
            !FileManager.default.fileExists(atPath: root.appendingPathComponent($0).path)
        }
        if !missing.isEmpty { throw ModelStoreError.missingFiles(missing) }
    }

    public nonisolated static func sha256(of url: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 4 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    public nonisolated func diskUsage(_ spec: ModelSpec) -> Int64 {
        let root = ModelPaths.bundle(for: spec)
        var total: Int64 = 0
        if let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.fileSizeKey]) {
            for case let url as URL in walker {
                total += Int64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
            }
        }
        return total
    }
}

/// One URLSession download at a time, with byte progress and a destination path.
final class FileDownloader: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private struct Handler {
        let destination: URL
        let onProgress: (Int64, Int64) -> Void
        let continuation: CheckedContinuation<Void, Error>
    }

    private let lock = NSLock()
    private var handlers: [Int: Handler] = [:]
    private var session: URLSession!

    override init() {
        super.init()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 60
        config.timeoutIntervalForResource = 7200
        config.httpAdditionalHeaders = ["User-Agent": "DictaFlow/0.1 (macOS)"]
        session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }

    func download(
        _ url: URL,
        to destination: URL,
        onProgress: @escaping (Int64, Int64) -> Void
    ) async throws {
        try await withCheckedThrowingContinuation { continuation in
            let task = session.downloadTask(with: url)
            lock.lock()
            handlers[task.taskIdentifier] = Handler(
                destination: destination,
                onProgress: onProgress,
                continuation: continuation
            )
            lock.unlock()
            task.resume()
        }
    }

    private func take(_ id: Int) -> Handler? {
        lock.lock()
        defer { lock.unlock() }
        return handlers.removeValue(forKey: id)
    }

    private func peek(_ id: Int) -> Handler? {
        lock.lock()
        defer { lock.unlock() }
        return handlers[id]
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        peek(downloadTask.taskIdentifier)?.onProgress(totalBytesWritten, totalBytesExpectedToWrite)
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {
        guard let handler = peek(downloadTask.taskIdentifier) else { return }
        let status = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            _ = take(downloadTask.taskIdentifier)
            handler.continuation.resume(
                throwing: ModelStoreError.downloadFailed(handler.destination.lastPathComponent, status)
            )
            return
        }
        do {
            try? FileManager.default.removeItem(at: handler.destination)
            try FileManager.default.moveItem(at: location, to: handler.destination)
        } catch {
            _ = take(downloadTask.taskIdentifier)
            handler.continuation.resume(throwing: error)
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let handler = take(task.taskIdentifier) else { return }
        if let error {
            handler.continuation.resume(throwing: ModelStoreError.network(error.localizedDescription))
        } else {
            handler.continuation.resume()
        }
    }
}
