import Foundation
import OSLog
import Security

enum KeychainHelper {
    private static let service = "com.flowly.music.ios"
    private static let logger = Logger(subsystem: "com.flowly.music.ios", category: "Keychain")

    @discardableResult
    static func save(key: String, value: String) -> Bool {
        guard let data = value.data(using: .utf8) else { return false }
        return saveData(key: key, data: data)
    }

    @discardableResult
    static func saveData(key: String, data: Data) -> Bool {
        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key
        ]
        SecItemDelete(baseQuery as CFDictionary)

        var addQuery = baseQuery
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(addQuery as CFDictionary, nil)
        if status != errSecSuccess {
            logger.error("Keychain save failed for key=\(key, privacy: .public) status=\(status)")
            return false
        }
        return true
    }

    static func load(key: String) -> String? {
        guard let data = loadData(key: key),
              let value = String(data: data, encoding: .utf8) else {
            return nil
        }
        return value
    }

    static func loadData(key: String) -> Data? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound {
            return nil
        }
        if status != errSecSuccess {
            logger.error("Keychain load failed for key=\(key, privacy: .public) status=\(status)")
            return nil
        }
        return result as? Data
    }

    /// Re-saves an existing item with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`
    /// if its attributes were created under an older policy.
    static func ensureDeviceOnlyAccessibility(key: String) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
            kSecReturnAttributes as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess,
              let attrs = result as? [String: Any] else { return }
        let currentAccessible = attrs[kSecAttrAccessible as String] as? String
        let targetAccessible = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String
        guard currentAccessible != targetAccessible,
              let data = loadData(key: key) else { return }
        _ = saveData(key: key, data: data)
    }

    static func delete(key: String) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key
        ]
        let status = SecItemDelete(query as CFDictionary)
        if status != errSecSuccess && status != errSecItemNotFound {
            logger.error("Keychain delete failed for key=\(key, privacy: .public) status=\(status)")
        }
    }
}
