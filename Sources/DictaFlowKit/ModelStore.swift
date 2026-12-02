import Foundation
import CryptoKit

public enum ModelStoreError: LocalizedError {
    case downloadFailed(String, Int)
    case checksumMismatch(String)
    case missingFiles([String])
    case network(String)
    case diskFull(needed: Int64, free: Int64)
    case cancelled

    public var errorDescription: String? {
        switch self {
        case .downloadFailed(let file, let code):
            return "Download von \(file) fehlgeschlagen (HTTP \(code)). Später noch einmal versuchen."
        case .checksumMismatch(let file):
            return "Prüfsumme von \(file) stimmt nicht — Datei verworfen. Bitte erneut laden."
        case .missingFiles(let files):
            return "Modell unvollständig: \(files.joined(separator: ", "))"
        case .network(let message):
            return "Keine Verbindung zum Download-Server: \(message)"
        case .diskFull(let needed, let free):
            let formatter = ByteCountFormatter()
            return "Zu wenig Speicherplatz: \(formatter.string(fromByteCount: needed)) nötig, \(formatter.string(fromByteCount: free)) frei."
        case .cancelled:
            return "Download abgebrochen."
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

    /// Where a bundle lives, without creating anything — for checks.
    public static func location(for spec: ModelSpec) -> URL {
        support.appendingPathComponent("Models/\(spec.folder)", isDirectory: true)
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
    private var running: [String: Task<URL, Error>] = [:]
    private let downloader = FileDownloader()

    public init() {}

    /// Written after every file passed its checksum. A bundle without it was either
    /// interrupted between download and verification, or comes from an older build.
    static let marker = ".verified"

    public nonisolated func isInstalled(_ spec: ModelSpec) -> Bool {
        let root = ModelPaths.location(for: spec)
        return spec.requiredFiles.allSatisfy {
            FileManager.default.fileExists(atPath: root.appendingPathComponent($0).path)
        }
    }

    public nonisolated func isVerified(_ spec: ModelSpec) -> Bool {
        FileManager.default.fileExists(
            atPath: ModelPaths.location(for: spec).appendingPathComponent(Self.marker).path
        )
    }

    /// Checks an installed bundle that has no marker yet (older build, or the app quit
    /// during verification). Hashing 330 MB takes about a second.
    public func verifyInstalled(_ spec: ModelSpec) throws {
        guard isInstalled(spec), !isVerified(spec) else { return }
        let root = ModelPaths.bundle(for: spec)
        try verify(spec, root: root)
        writeMarker(root)
        AppLog.write("model verified after the fact: \(spec.id)")
    }

    public func isDownloading(_ spec: ModelSpec) -> Bool { running[spec.id] != nil }

    /// Deletes a downloaded bundle. The 346 MB per model are worth reclaiming.
    public func remove(_ spec: ModelSpec) throws {
        running[spec.id]?.cancel()
        let root = ModelPaths.location(for: spec)
        if FileManager.default.fileExists(atPath: root.path) {
            try FileManager.default.removeItem(at: root)
        }
    }

    public func cancel(_ spec: ModelSpec) {
        running[spec.id]?.cancel()
    }

    public func install(
        _ spec: ModelSpec,
        progress: @escaping @Sendable (ModelStatus) -> Void
    ) async throws -> URL {
        let root = ModelPaths.bundle(for: spec)
        if isInstalled(spec), isVerified(spec) {
            progress(.ready)
            return root
        }
        if let task = running[spec.id] {
            return try await task.value
        }
        let task = Task<URL, Error> {
            try await self.download(spec, into: root, progress: progress)
            return root
        }
        running[spec.id] = task
        defer { running[spec.id] = nil }
        do {
            return try await task.value
        } catch is CancellationError {
            throw ModelStoreError.cancelled
        } catch let error as URLError where error.code == .cancelled {
            throw ModelStoreError.cancelled
        }
    }

    private func download(
        _ spec: ModelSpec,
        into root: URL,
        progress: @escaping @Sendable (ModelStatus) -> Void
    ) async throws {
        let fm = FileManager.default
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        try? fm.removeItem(at: root.appendingPathComponent(Self.marker))

        let total = spec.files.reduce(Int64(0)) { $0 + (spec.sizes[$1] ?? 0) }
        var completed: Int64 = 0
        progress(.downloading(0))

        // Only what is still missing counts, plus room for the ANE compile cache.
        let missing = spec.files.reduce(Int64(0)) { sum, file in
            let url = root.appendingPathComponent(file)
            let have = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? 0
            let want = spec.sizes[file] ?? 0
            return sum + (have == want ? 0 : want)
        }
        let needed = missing + 200_000_000
        if let free = Self.freeSpace(at: root), free < needed {
            throw ModelStoreError.diskFull(needed: needed, free: free)
        }

        for file in spec.files {
            try Task.checkCancellation()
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
            } catch is CancellationError {
                throw ModelStoreError.cancelled
            } catch {
                throw ModelStoreError.network(error.localizedDescription)
            }
            // A truncated body still ends with HTTP 200 now and then.
            if expected > 0,
               let size = try? destination.resourceValues(forKeys: [.fileSizeKey]).fileSize,
               Int64(size) != expected {
                try? fm.removeItem(at: destination)
                throw ModelStoreError.network("\(file) unvollständig übertragen")
            }
            completed += expected
            if total > 0 { progress(.downloading(min(1, Double(completed) / Double(total)))) }
        }

        progress(.verifying)
        try verify(spec, root: root)
        writeMarker(root)
        progress(.ready)
    }

    private nonisolated func writeMarker(_ root: URL) {
        try? Data().write(to: root.appendingPathComponent(Self.marker))
    }

    static func freeSpace(at url: URL) -> Int64? {
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        return values?.volumeAvailableCapacityForImportantUsage
    }

    private func verify(_ spec: ModelSpec, root: URL) throws {
        let sumsURL = root.appendingPathComponent("SHA256SUMS")
        guard let text = try? String(contentsOf: sumsURL, encoding: .utf8) else {
            AppLog.write("verify: no SHA256SUMS for \(spec.id), checking presence only")
            let missing = spec.requiredFiles.filter {
                !FileManager.default.fileExists(atPath: root.appendingPathComponent($0).path)
            }
            if !missing.isEmpty { throw ModelStoreError.missingFiles(missing) }
            return
        }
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
        let task = session.downloadTask(with: url)
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
                lock.lock()
                handlers[task.taskIdentifier] = Handler(
                    destination: destination,
                    onProgress: onProgress,
                    continuation: continuation
                )
                lock.unlock()
                task.resume()
            }
        } onCancel: {
            task.cancel()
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
            if (error as? URLError)?.code == .cancelled {
                handler.continuation.resume(throwing: CancellationError())
                return
            }
            handler.continuation.resume(throwing: ModelStoreError.network(error.localizedDescription))
        } else {
            handler.continuation.resume()
        }
    }
}
