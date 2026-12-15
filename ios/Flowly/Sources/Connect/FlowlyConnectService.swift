import Foundation
import Network
import Observation

struct ConnectDevice: Identifiable, Hashable {
    let id: String
    let name: String
    let endpointDescription: String
    let isLocal: Bool
    var isActive: Bool
}

struct ConnectCommandPayload: Codable {
    let cmd: String
    let val: Double?
    let trackId: String?
}

@MainActor
@Observable
final class FlowlyConnectService {
    private var browser: NWBrowser?
    private var activeConnection: NWConnection?
    private var endpointMap: [String: NWEndpoint] = [:]

    private(set) var discoveredDevices: [ConnectDevice] = []
    private(set) var activeDeviceId: String = "this-iphone"
    private(set) var connectedDeviceName: String?

    func startBrowsing() {
        let params = NWParameters()
        params.includePeerToPeer = true
        let browser = NWBrowser(for: .bonjour(type: "_flowly-connect._tcp", domain: nil), using: params)

        browser.browseResultsChangedHandler = { [weak self] results, _ in
            Task { @MainActor in
                guard let self else { return }
                var newMap: [String: NWEndpoint] = [:]
                self.discoveredDevices = results.compactMap { result in
                    guard case let .service(name, type, domain, _) = result.endpoint else {
                        return nil
                    }
                    let id = "\(name).\(type).\(domain)"
                    newMap[id] = result.endpoint
                    return ConnectDevice(
                        id: id,
                        name: name,
                        endpointDescription: "Wi-Fi",
                        isLocal: true,
                        isActive: self.activeDeviceId == id
                    )
                }
                self.endpointMap = newMap
            }
        }

        browser.start(queue: .main)
        self.browser = browser
    }

    func connect(to device: ConnectDevice) {
        if device.id == "this-iphone" {
            activeConnection?.cancel()
            activeConnection = nil
            activeDeviceId = "this-iphone"
            connectedDeviceName = nil
            return
        }

        guard let endpoint = endpointMap[device.id] else { return }
        activeConnection?.cancel()

        let wsOptions = NWProtocolWebSocket.Options()
        wsOptions.autoReplyPing = true
        let params = NWParameters.tcp
        params.defaultProtocolStack.applicationProtocols.insert(wsOptions, at: 0)

        let conn = NWConnection(to: endpoint, using: params)
        conn.stateUpdateHandler = { [weak self] state in
            Task { @MainActor in
                switch state {
                case .ready:
                    self?.activeDeviceId = device.id
                    self?.connectedDeviceName = device.name
                case .failed, .cancelled:
                    if self?.activeDeviceId == device.id {
                        self?.activeDeviceId = "this-iphone"
                        self?.connectedDeviceName = nil
                    }
                default:
                    break
                }
            }
        }
        conn.start(queue: .main)
        activeConnection = conn
    }

    func sendCommand(cmd: String, val: Double? = nil, trackId: String? = nil) {
        guard let conn = activeConnection,
              let data = try? JSONEncoder().encode(ConnectCommandPayload(cmd: cmd, val: val, trackId: trackId)) else {
            return
        }
        let metadata = NWProtocolWebSocket.Metadata(opcode: .text)
        let context = NWConnection.ContentContext(identifier: "wsText", metadata: [metadata])
        conn.send(content: data, contentContext: context, isComplete: true, completion: .idempotent)
    }

    func stopBrowsing() {
        browser?.cancel()
        browser = nil
    }

    func resyncIfNeeded() {
        if browser == nil {
            startBrowsing()
        }
    }
}
