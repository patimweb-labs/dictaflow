// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "DictaFlow",
    platforms: [.macOS(.v15)],
    products: [
        .executable(name: "DictaFlow", targets: ["DictaFlowApp"]),
        .executable(name: "dictaflow-cli", targets: ["dictaflow-cli"]),
        .executable(name: "dictaflow-snapshot", targets: ["dictaflow-snapshot"]),
        .library(name: "DictaFlowKit", targets: ["DictaFlowKit"]),
    ],
    targets: [
        .binaryTarget(
            name: "PhononCoreML",
            path: "Vendor/PhononCoreML.xcframework"
        ),
        .target(
            name: "DictaFlowKit",
            dependencies: ["PhononCoreML"]
        ),
        .target(
            name: "DictaFlowUI",
            dependencies: ["DictaFlowKit"],
            resources: [.copy("Resources/Fonts"), .copy("Resources/Brand")]
        ),
        .executableTarget(
            name: "DictaFlowApp",
            dependencies: ["DictaFlowUI"]
        ),
        .executableTarget(
            name: "dictaflow-snapshot",
            dependencies: ["DictaFlowUI"]
        ),
        .executableTarget(
            name: "dictaflow-cli",
            dependencies: ["DictaFlowKit"]
        ),
        .testTarget(
            name: "DictaFlowKitTests",
            dependencies: ["DictaFlowKit"]
        ),
    ],
    swiftLanguageModes: [.v5]
)
