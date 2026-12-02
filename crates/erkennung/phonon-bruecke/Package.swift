// swift-tools-version:6.0
// Die einzige Stelle mit Swift: eine C-Schnittstelle um PhononCoreML, damit
// die Rust-App die Neural Engine des Macs nutzen kann. Sonst nichts.
import PackageDescription

let package = Package(
    name: "PhononBruecke",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "PhononBruecke", type: .dynamic, targets: ["PhononBruecke"]),
    ],
    targets: [
        .binaryTarget(name: "PhononCoreML", path: "../../../Vendor/PhononCoreML.xcframework"),
        .target(
            name: "PhononBruecke",
            dependencies: ["PhononCoreML"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
