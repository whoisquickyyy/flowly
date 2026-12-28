import Foundation

@main
struct NetworkRouteRecoveryTests {
    static func assertTrue(_ cond: Bool, _ msg: String, file: String = #file, line: Int = #line) {
        if !cond {
            fputs("FAIL [\(file):\(line)]: \(msg)\n", stderr)
            exit(1)
        }
    }

    static func main() {
        testVpnToggleOnSameWifiTriggersRecovery()
        testWifiToCellularTriggersRecovery()
        testNetworkDropAndRecoveryTriggersRecovery()
        testIdenticalSatisfiedRouteDoesNotRetrigger()
        print("NetworkRouteRecoveryTests: 4/4 passed")
    }

    static func testVpnToggleOnSameWifiTriggersRecovery() {
        var tracker = NetworkRouteTracker()
        let wifi = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "wifi",
            interfaceNames: ["en0"],
            gateways: ["192.168.1.1"],
            isExpensive: false,
            isConstrained: false
        )
        // Initial path observation should not trigger spurious recovery
        assertTrue(!tracker.evaluate(wifi), "Initial satisfied route must not trigger recovery")

        // VPN turns ON: Wi-Fi is still active, utun3 appears
        let wifiVpnOn = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "wifi",
            interfaceNames: ["en0", "utun3"],
            gateways: ["192.168.1.1"],
            isExpensive: false,
            isConstrained: false
        )
        assertTrue(tracker.evaluate(wifiVpnOn), "VPN ON (utun added on same Wi-Fi) MUST trigger recovery")

        // VPN turns OFF: utun3 disappears
        assertTrue(tracker.evaluate(wifi), "VPN OFF (utun removed on same Wi-Fi) MUST trigger recovery")
    }

    static func testWifiToCellularTriggersRecovery() {
        var tracker = NetworkRouteTracker()
        let wifi = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "wifi",
            interfaceNames: ["en0"],
            gateways: ["192.168.1.1"],
            isExpensive: false,
            isConstrained: false
        )
        _ = tracker.evaluate(wifi)

        let lte = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "cellular",
            interfaceNames: ["pdp_ip0"],
            gateways: [],
            isExpensive: true,
            isConstrained: false
        )
        assertTrue(tracker.evaluate(lte), "Wi-Fi -> LTE MUST trigger recovery")
    }

    static func testNetworkDropAndRecoveryTriggersRecovery() {
        var tracker = NetworkRouteTracker()
        let wifi = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "wifi",
            interfaceNames: ["en0"],
            gateways: ["192.168.1.1"],
            isExpensive: false,
            isConstrained: false
        )
        _ = tracker.evaluate(wifi)

        let offline = NetworkRouteSignature(
            isSatisfied: false,
            interfaceKind: "other",
            interfaceNames: [],
            gateways: [],
            isExpensive: false,
            isConstrained: false
        )
        assertTrue(!tracker.evaluate(offline), "Going offline should not trigger recovery yet")
        assertTrue(tracker.evaluate(wifi), "Recovering from offline MUST trigger recovery")
    }

    static func testIdenticalSatisfiedRouteDoesNotRetrigger() {
        var tracker = NetworkRouteTracker()
        let wifi = NetworkRouteSignature(
            isSatisfied: true,
            interfaceKind: "wifi",
            interfaceNames: ["en0"],
            gateways: ["192.168.1.1"],
            isExpensive: false,
            isConstrained: false
        )
        _ = tracker.evaluate(wifi)
        assertTrue(!tracker.evaluate(wifi), "Identical satisfied route must not retrigger")
    }
}
