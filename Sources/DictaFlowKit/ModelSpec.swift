import Foundation

/// A downloadable Phonon Core ML package.
public struct ModelSpec: Hashable, Identifiable, Sendable {
    public let id: String
    /// Hugging Face repo id.
    public let repo: String
    /// Folder name of the downloaded bundle inside the models directory.
    public let folder: String
    /// The `.mlpackage` directory name inside the bundle.
    public let package: String
    /// Files that must exist for the bundle to be usable, relative to the bundle root.
    public let requiredFiles: [String]
    /// Everything the app downloads, relative to the repo root.
    public let files: [String]
    /// Published size of every file that carries weight, for download progress.
    public let sizes: [String: Int64]
    public let downloadBytes: Int64
    public let title: String
    public let detail: String

    public static let multilingual = ModelSpec(
        id: "phonon-2.5",
        repo: "FermionResearch/Phonon-2.5-CoreML",
        folder: "Phonon-2.5-CoreML",
        package: "Phonon-2.5.mlpackage",
        requiredFiles: [
            "manifest.json",
            "decoder.bin",
            "Phonon-2.5.mlpackage/Manifest.json",
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel",
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/weights/weight.bin",
        ],
        files: [
            "manifest.json",
            "decoder.bin",
            "SHA256SUMS",
            "NOTICE",
            "LICENSE-WEIGHTS-CC-BY-4.0.txt",
            "LICENSE-RUNTIME-Apache-2.0.txt",
            "Phonon-2.5.mlpackage/Manifest.json",
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel",
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/weights/weight.bin",
        ],
        sizes: [
            "manifest.json": 577,
            "decoder.bin": 13_301_279,
            "SHA256SUMS": 1_982,
            "NOTICE": 2_000,
            "LICENSE-WEIGHTS-CC-BY-4.0.txt": 2_000,
            "LICENSE-RUNTIME-Apache-2.0.txt": 2_000,
            "Phonon-2.5.mlpackage/Manifest.json": 400,
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/model.mlmodel": 2_500_000,
            "Phonon-2.5.mlpackage/Data/com.apple.CoreML/weights/weight.bin": 330_118_656,
        ],
        downloadBytes: 346_600_000,
        title: "Phonon-2.5",
        detail: "25 Sprachen, automatische Spracherkennung"
    )

    public func resolveURL(for file: String) -> URL {
        // "resolve/main" redirects to the CDN; URLSession follows the redirect.
        let escaped = file.split(separator: "/").map {
            $0.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? String($0)
        }.joined(separator: "/")
        return URL(string: "https://huggingface.co/\(repo)/resolve/main/\(escaped)")!
    }
}

/// The 25 languages Phonon-2.5 recognises. It picks the language itself — there is no
/// language parameter, so this list is a label and a metadata field, not a switch.
public struct SpokenLanguage: Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    /// Phonon-2.5 word error rate on FLEURS for this language, in percent.
    public let fleursWER: Double?

    public static let all: [SpokenLanguage] = [
        .init(id: "en", name: "Englisch", fleursWER: 6.58),
        .init(id: "de", name: "Deutsch", fleursWER: 6.67),
        .init(id: "fr", name: "Französisch", fleursWER: 8.12),
        .init(id: "es", name: "Spanisch", fleursWER: 4.80),
        .init(id: "it", name: "Italienisch", fleursWER: 5.21),
        .init(id: "pt", name: "Portugiesisch", fleursWER: 6.53),
        .init(id: "nl", name: "Niederländisch", fleursWER: 9.21),
        .init(id: "pl", name: "Polnisch", fleursWER: 10.20),
        .init(id: "ru", name: "Russisch", fleursWER: 8.67),
        .init(id: "uk", name: "Ukrainisch", fleursWER: 7.89),
        .init(id: "ro", name: "Rumänisch", fleursWER: 11.88),
        .init(id: "cs", name: "Tschechisch", fleursWER: 10.40),
        .init(id: "sk", name: "Slowakisch", fleursWER: 8.89),
        .init(id: "bg", name: "Bulgarisch", fleursWER: 13.34),
        .init(id: "hr", name: "Kroatisch", fleursWER: 12.24),
        .init(id: "sv", name: "Schwedisch", fleursWER: 14.53),
        .init(id: "da", name: "Dänisch", fleursWER: 18.20),
        .init(id: "fi", name: "Finnisch", fleursWER: 12.02),
        .init(id: "et", name: "Estnisch", fleursWER: 11.91),
        .init(id: "lv", name: "Lettisch", fleursWER: 14.92),
        .init(id: "lt", name: "Litauisch", fleursWER: 17.94),
        .init(id: "hu", name: "Ungarisch", fleursWER: 15.45),
        .init(id: "sl", name: "Slowenisch", fleursWER: 18.53),
        .init(id: "mt", name: "Maltesisch", fleursWER: 17.91),
        .init(id: "el", name: "Griechisch", fleursWER: 20.83),
    ]

    public static func named(_ id: String) -> SpokenLanguage? {
        all.first { $0.id == id }
    }
}
