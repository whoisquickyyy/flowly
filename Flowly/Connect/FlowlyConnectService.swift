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

struct ConnectRemoteStatePayload: Codable, Equatable {
    let trackId: String?
    let isPlaying: Bool?
    let positionSec: Double?
    let volume: Double?
}

@MainActor
@Observable
final class FlowlyConnectService {
    private var browser: NWBrowser?
    private var activeConnection: NWConnection?
    private var endpointMap: [String: NWEndpoint] = [:]
    private var connectionGeneration: UInt64 = 0

    private(set) var discoveredDevices: [ConnectDevice] = []
    private(set) var activeDeviceId: String = "this-iphone"
    private(set) var connectedDeviceName: String?
    private(set) var lastRemoteState: ConnectRemoteStatePayload?
    private(set) var lastError: String?

    func startBrowsing() {
        browser?.cancel()
        browser = nil
        lastError = nil

        let params = NWParameters()
        params.includePeerToPeer = true
        let browser = NWBrowser(for: .bonjour(type: "_flowly-connect._tcp", domain: nil), using: params)

        browser.stateUpdateHandler = { [weak self] state in
            Task { @MainActor in
                guard let self, self.browser === browser else { return }
                switch state {
                case .failed(let error):
                    self.lastError = error.localizedDescription
                    browser.cancel()
                    self.browser = nil
                case .waiting(let error):
                    self.lastError = error.localizedDescription
                case .ready:
                    self.lastError = nil
                default:
                    break
                }
            }
        }

        browser.browseResultsChangedHandler = { [weak self] results, _ in
            Task { @MainActor in
                guard let self, self.browser === browser else { return }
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
            disconnect()
            return
        }

        guard let endpoint = endpointMap[device.id] else { return }
        disconnect()
        lastError = nil

        connectionGeneration &+= 1
        let gen = connectionGeneration

        let wsOptions = NWProtocolWebSocket.Options()
        wsOptions.autoReplyPing = true
        let params = NWParameters.tcp
        params.defaultProtocolStack.applicationProtocols.insert(wsOptions, at: 0)

        let conn = NWConnection(to: endpoint, using: params)
        conn.stateUpdateHandler = { [weak self] state in
            Task { @MainActor in
                guard let self, self.connectionGeneration == gen, self.activeConnection === conn else { return }
                switch state {
                case .ready:
                    self.lastError = nil
                    self.activeDeviceId = device.id
                    self.connectedDeviceName = device.name
                    self.receiveLoop(on: conn, generation: gen)
                case .failed(let error):
                    self.lastError = error.localizedDescription
                    if self.activeDeviceId == device.id {
                        self.activeDeviceId = "this-iphone"
                        self.connectedDeviceName = nil
                    }
                    self.activeConnection = nil
                case .cancelled:
                    if self.activeDeviceId == device.id {
                        self.activeDeviceId = "this-iphone"
                        self.connectedDeviceName = nil
                    }
                default:
                    break
                }
            }
        }
        conn.start(queue: .main)
        activeConnection = conn
    }

    func disconnect() {
        connectionGeneration &+= 1
        activeConnection?.cancel()
        activeConnection = nil
        activeDeviceId = "this-iphone"
        connectedDeviceName = nil
        lastRemoteState = nil
    }

    private func receiveLoop(on conn: NWConnection, generation: UInt64) {
        conn.receiveMessage { [weak self] content, _, _, error in
            Task { @MainActor in
                guard let self,
                      self.connectionGeneration == generation,
                      self.activeConnection === conn else { return }
                if let error {
                    self.lastError = error.localizedDescription
                    self.disconnect()
                    return
                }
                if let data = content,
                   data.count <= 32_768,
                   let decoded = try? JSONDecoder().decode(ConnectRemoteStatePayload.self, from: data) {
                    self.lastRemoteState = decoded
                }
                self.receiveLoop(on: conn, generation: generation)
            }
        }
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
