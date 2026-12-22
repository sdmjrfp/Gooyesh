// swift-tools-version:5.10
import PackageDescription

let package = Package(
    name: "Gooyesh",
    platforms: [.macOS(.v14)],
    targets: [
        .executableTarget(
            name: "Gooyesh",
            path: "Sources/Gooyesh",
            linkerSettings: [
                .linkedFramework("AVFoundation"),
                .linkedFramework("Carbon"),
            ]
        ),
    ]
)
