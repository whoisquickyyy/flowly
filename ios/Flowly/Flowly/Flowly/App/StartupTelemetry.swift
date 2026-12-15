import Foundation
import OSLog

/// Lightweight OSSignposter instrumentation for startup and sync phases.
enum StartupTelemetry {
    private static let signposter = OSSignposter(subsystem: "com.flowly.music.ios", category: "Startup")

    static func beginInterval(_ name: StaticString) -> OSSignpostIntervalState {
        let id = signposter.makeSignpostID()
        return signposter.beginInterval(name, id: id)
    }

    static func endInterval(_ name: StaticString, _ state: OSSignpostIntervalState) {
        signposter.endInterval(name, state)
    }

    static func emitEvent(_ name: StaticString) {
        let id = signposter.makeSignpostID()
        signposter.emitEvent(name, id: id)
    }
}
