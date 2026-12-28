import Foundation

/// Snapshot of the active OS network route used to detect VPN toggles (utun*),
/// Wi-Fi <-> Cellular handoffs, gateway changes, and offline -> online recovery.
struct NetworkRouteSignature: Equatable {
    let isSatisfied: Bool
    let interfaceKind: String
    let interfaceNames: [String]
    let gateways: [String]
    let isExpensive: Bool
    let isConstrained: Bool

    init(
        isSatisfied: Bool,
        interfaceKind: String,
        interfaceNames: [String],
        gateways: [String],
        isExpensive: Bool,
        isConstrained: Bool
    ) {
        self.isSatisfied = isSatisfied
        self.interfaceKind = interfaceKind
        self.interfaceNames = interfaceNames.sorted()
        self.gateways = gateways.sorted()
        self.isExpensive = isExpensive
        self.isConstrained = isConstrained
    }
}

/// Deterministic tracker that decides when an `NWPath` update represents a confirmed
/// route change or recovery requiring connection-pool & DNS invalidation.
struct NetworkRouteTracker {
    private(set) var wasSatisfied: Bool = false
    private(set) var lastSatisfiedSignature: NetworkRouteSignature?

    mutating func evaluate(_ signature: NetworkRouteSignature) -> Bool {
        guard signature.isSatisfied else {
            wasSatisfied = false
            return false
        }

        if !wasSatisfied {
            let hadPriorRoute = (lastSatisfiedSignature != nil)
            wasSatisfied = true
            lastSatisfiedSignature = signature
            return hadPriorRoute
        }

        if let prev = lastSatisfiedSignature, prev != signature {
            lastSatisfiedSignature = signature
            return true
        }

        lastSatisfiedSignature = signature
        return false
    }
}
