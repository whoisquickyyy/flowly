import Darwin
import Foundation
import Observation
import UIKit

enum PerformanceProfile: String, CaseIterable, Codable {
    case normal = "Normal"
    case eco = "Eco"
    case thermal = "Thermal"
}

struct DiagnosticEvent: Identifiable, Codable {
    let id: UUID
    let timestamp: Date
    let category: String
    let message: String

    init(timestamp: Date = Date(), category: String, message: String) {
        self.id = UUID()
        self.timestamp = timestamp
        self.category = category
        self.message = message
    }
}

struct StartupTimingsSnapshot: Codable {
    var cachedHomeRenderMs: Double?
    var coreInitMs: Double?
    var snapshotLoadMs: Double?
    var authValidationMs: Double?
}

struct WaveDiagnosticsSnapshot: Codable {
    var stationType: String = "Idle"
    var activeSeeds: [String] = []
    var sessionMode: String = "-"
    var sessionPrefix: String = "-"
    var batchPrefix: String = "-"
    var lastRawCount: Int = 0
    var lastAcceptedCount: Int = 0
    var lastExcludedQueueCount: Int = 0
    var lastExcludedHistoryCount: Int = 0
    var softHistoryRelaxed: Bool = false
    var prefetchCount: Int = 0
    var prefetchHitCount: Int = 0
    var prefetchMissCount: Int = 0
    var queueStarvationCount: Int = 0
    var lastRotorLatencyMs: Double?
    var lastUrlResolveMs: Double?
    var lastAudioPrepMs: Double?
    var feedbackQueuedCount: Int = 0
    var feedbackSentCount: Int = 0
    var feedbackFailedCount: Int = 0
    var retryOrErrorCount: Int = 0
    var lastError: String?
}

struct MetricStats: Codable {
    let count: Int
    let min: Double
    let avg: Double
    let max: Double
    let p95: Double

    static func compute(_ samples: [Double]) -> MetricStats? {
        guard !samples.isEmpty else { return nil }
        let sorted = samples.sorted()
        let count = sorted.count
        let sum = sorted.reduce(0, +)
        let p95Idx = Swift.min(count - 1, Int(Double(count - 1) * 0.95))
        return MetricStats(
            count: count,
            min: sorted.first ?? 0,
            avg: sum / Double(count),
            max: sorted.last ?? 0,
            p95: sorted[p95Idx]
        )
    }
}

struct DiagnosticSessionSummary: Codable {
    let title: String
    let startedAt: String
    let endedAt: String?
    let durationSec: Double
    let initialThermalState: String
    let finalThermalState: String
    let cpuStats: MetricStats?
    let memoryStatsMB: MetricStats?
}

@MainActor
@Observable
final class PerformanceCoordinator {
    static let shared = PerformanceCoordinator()

    private(set) var profile: PerformanceProfile = .normal
    private(set) var thermalState: ProcessInfo.ThermalState = ProcessInfo.processInfo.thermalState
    private(set) var isLowPowerMode: Bool = ProcessInfo.processInfo.isLowPowerModeEnabled
    private(set) var isReduceMotionEnabled: Bool = UIAccessibility.isReduceMotionEnabled
    private(set) var memoryWarningCount: Int = 0
    private(set) var isForeground: Bool = true

    var startupTimings = StartupTimingsSnapshot()
    var waveDiagnostics = WaveDiagnosticsSnapshot()

    // Diagnostic session & bounded ring buffer (200 events max, 3600 samples = 60m max)
    private(set) var isDiagnosticSessionActive: Bool = false
    private(set) var diagnosticSessionTitle: String = "Flowly Session"
    private(set) var diagnosticSessionStartedAt: Date?
    private(set) var diagnosticSessionEndedAt: Date?
    private var initialSessionThermal: String = "Nominal"
    private var cpuSamples: [Double] = []
    private var memorySamplesMB: [Double] = []
    private var sessionSampleTask: Task<Void, Never>?
    private let maxSampleCount = 3600
    private(set) var events: [DiagnosticEvent] = []
    private let maxEventCount = 200

    #if DEBUG
    var simulatedProfileOverride: PerformanceProfile? {
        didSet {
            recomputeProfile(immediate: true)
            if let ov = simulatedProfileOverride {
                recordEvent(category: "Perf", message: "Simulated profile override -> \(ov.rawValue)")
            } else {
                recordEvent(category: "Perf", message: "Simulated profile override cleared")
            }
        }
    }
    #endif

    private var recoveryTask: Task<Void, Never>?
    private var lastMemoryWarningAt: Date = .distantPast
    private let recoveryHysteresisSec: TimeInterval = 15.0

    var shouldPauseDecorativeAnimations: Bool {
        isReduceMotionEnabled || !isForeground || profile == .thermal || isLowPowerMode
    }

    var shouldPlayVideoArtwork: Bool {
        !isReduceMotionEnabled && isForeground && profile == .normal
    }

    var shouldAllowPrefetch: Bool {
        profile == .normal && isForeground
    }

    var shouldDeferHeavyAnalysis: Bool {
        profile != .normal
    }

    private init() {
        observeSystemNotifications()
        recomputeProfile(immediate: true)
    }

    private func observeSystemNotifications() {
        let nc = NotificationCenter.default
        nc.addObserver(
            forName: ProcessInfo.thermalStateDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.thermalState = ProcessInfo.processInfo.thermalState
                self.recomputeProfile(immediate: false)
            }
        }

        nc.addObserver(
            forName: .NSProcessInfoPowerStateDidChange,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.isLowPowerMode = ProcessInfo.processInfo.isLowPowerModeEnabled
                self.recomputeProfile(immediate: false)
            }
        }

        nc.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.memoryWarningCount += 1
                self.lastMemoryWarningAt = Date()
                self.recordEvent(category: "Memory", message: "didReceiveMemoryWarning (#\(self.memoryWarningCount))")
                self.recomputeProfile(immediate: true)
            }
        }

        nc.addObserver(
            forName: UIAccessibility.reduceMotionStatusDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.isReduceMotionEnabled = UIAccessibility.isReduceMotionEnabled
            }
        }
    }

    func updateScenePhase(_ active: Bool) {
        isForeground = active
        if !active {
            recoveryTask?.cancel()
        } else {
            recomputeProfile(immediate: false)
        }
    }

    private func desiredProfile() -> PerformanceProfile {
        #if DEBUG
        if let simulated = simulatedProfileOverride {
            return simulated
        }
        #endif
        let recentMemoryPressure = Date().timeIntervalSince(lastMemoryWarningAt) < recoveryHysteresisSec
        if thermalState == .serious || thermalState == .critical || recentMemoryPressure {
            return .thermal
        }
        if isLowPowerMode || thermalState == .fair {
            return .eco
        }
        return .normal
    }

    private func recomputeProfile(immediate: Bool) {
        let target = desiredProfile()
        if target == profile {
            recoveryTask?.cancel()
            recoveryTask = nil
            return
        }

        let isDowngrade = rank(target) > rank(profile)
        if immediate || isDowngrade {
            recoveryTask?.cancel()
            recoveryTask = nil
            let prev = profile
            profile = target
            recordEvent(category: "Perf", message: "Profile \(prev.rawValue) -> \(target.rawValue)")
            return
        }

        // Hysteresis before recovering to a higher-workload profile.
        guard recoveryTask == nil else { return }
        let waitSec = recoveryHysteresisSec
        recoveryTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(waitSec))
            guard !Task.isCancelled, let self else { return }
            self.recoveryTask = nil
            let verifiedTarget = self.desiredProfile()
            if self.rank(verifiedTarget) < self.rank(self.profile) {
                let prev = self.profile
                self.profile = verifiedTarget
                self.recordEvent(category: "Perf", message: "Recovered \(prev.rawValue) -> \(verifiedTarget.rawValue)")
            }
        }
    }

    private func rank(_ p: PerformanceProfile) -> Int {
        switch p {
        case .normal: return 0
        case .eco: return 1
        case .thermal: return 2
        }
    }

    // MARK: - Diagnostic Session & Bounded Buffer

    static func thermalLabel(for state: ProcessInfo.ThermalState) -> String {
        switch state {
        case .nominal: return "Nominal"
        case .fair: return "Fair"
        case .serious: return "Serious"
        case .critical: return "Critical"
        @unknown default: return "Unknown"
        }
    }

    func startDiagnosticSession(title: String = "Flowly Session") {
        stopDiagnosticSession(silent: true)
        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        diagnosticSessionTitle = cleanTitle.isEmpty ? "Flowly Session" : cleanTitle
        isDiagnosticSessionActive = true
        diagnosticSessionStartedAt = Date()
        diagnosticSessionEndedAt = nil
        initialSessionThermal = Self.thermalLabel(for: thermalState)
        cpuSamples.removeAll()
        memorySamplesMB.removeAll()
        recordEvent(category: "HUD", message: "Diagnostic session started (profile=\(profile.rawValue), thermal=\(initialSessionThermal))")

        sessionSampleTask = Task { [weak self] in
            // Auto-stop after 60 minutes (3600 samples at 1 Hz).
            for _ in 0..<3600 {
                guard !Task.isCancelled, let self, self.isDiagnosticSessionActive else { break }
                if let mem = Self.currentMemoryFootprintMB() {
                    self.memorySamplesMB.append(mem)
                    if self.memorySamplesMB.count > self.maxSampleCount {
                        self.memorySamplesMB.removeFirst()
                    }
                }
                if let cpu = Self.currentProcessCPUPercent() {
                    self.cpuSamples.append(cpu)
                    if self.cpuSamples.count > self.maxSampleCount {
                        self.cpuSamples.removeFirst()
                    }
                }
                try? await Task.sleep(for: .seconds(1))
            }
            if let self, self.isDiagnosticSessionActive {
                self.stopDiagnosticSession()
            }
        }
    }

    func stopDiagnosticSession(silent: Bool = false) {
        sessionSampleTask?.cancel()
        sessionSampleTask = nil
        let wasActive = isDiagnosticSessionActive
        isDiagnosticSessionActive = false
        if wasActive {
            diagnosticSessionEndedAt = Date()
            if !silent {
                recordEvent(category: "HUD", message: "Diagnostic session stopped (samples=\(memorySamplesMB.count))")
            }
        }
    }

    func currentSessionSummary() -> DiagnosticSessionSummary? {
        guard let started = diagnosticSessionStartedAt else { return nil }
        let end = diagnosticSessionEndedAt ?? Date()
        let iso = ISO8601DateFormatter()
        return DiagnosticSessionSummary(
            title: diagnosticSessionTitle,
            startedAt: iso.string(from: started),
            endedAt: diagnosticSessionEndedAt.map { iso.string(from: $0) },
            durationSec: max(0, end.timeIntervalSince(started)),
            initialThermalState: initialSessionThermal,
            finalThermalState: Self.thermalLabel(for: thermalState),
            cpuStats: MetricStats.compute(cpuSamples),
            memoryStatsMB: MetricStats.compute(memorySamplesMB)
        )
    }

    func recordEvent(category: String, message: String, onlyWhenSessionActive: Bool = false) {
        if onlyWhenSessionActive && !isDiagnosticSessionActive { return }
        events.append(DiagnosticEvent(category: category, message: message))
        if events.count > maxEventCount {
            events.removeFirst(events.count - maxEventCount)
        }
    }

    func clearEvents() {
        events.removeAll()
    }

    // MARK: - Public API Process Metrics (Sampled on demand, never polled continuously)

    static func currentMemoryFootprintMB() -> Double? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size) / 4
        let kerr: kern_return_t = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard kerr == KERN_SUCCESS else { return nil }
        return Double(info.phys_footprint) / (1024.0 * 1024.0)
    }

    static func currentProcessCPUPercent() -> Double? {
        var threadList: thread_act_array_t?
        var threadCount: mach_msg_type_number_t = 0
        let kr = task_threads(mach_task_self_, &threadList, &threadCount)
        guard kr == KERN_SUCCESS, let list = threadList else { return nil }
        defer {
            let size = vm_size_t(MemoryLayout<thread_t>.stride * Int(threadCount))
            vm_deallocate(mach_task_self_, vm_address_t(bitPattern: list), size)
        }

        var totalPct: Double = 0
        for i in 0..<Int(threadCount) {
            var info = thread_basic_info()
            var infoCount = mach_msg_type_number_t(MemoryLayout<thread_basic_info_data_t>.size / MemoryLayout<integer_t>.size)
            let tkr = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(infoCount)) {
                    thread_info(list[i], thread_flavor_t(THREAD_BASIC_INFO), $0, &infoCount)
                }
            }
            if tkr == KERN_SUCCESS && (info.flags & TH_FLAGS_IDLE) == 0 {
                totalPct += Double(info.cpu_usage) / Double(TH_USAGE_SCALE) * 100.0
            }
        }
        return totalPct
    }
}
