import Foundation
import SwiftUI

struct FlowlyPublicTrack: Codable, Equatable {
    let id: String
    let title: String
    let artist: String
    let artwork: String
    let duration: Double?
    let source: String?
}

struct FlowlyProfile: Codable, Equatable {
    let id: String
    var username: String
    var tag: String
    var avatarUrl: String
    var role: String?
    var isBeta: Bool?
    var totalMinutes: Int?
    var topArtists: [String]?
    var nowPlaying: FlowlyPublicTrack?
    var customColor: String?
    var customStatus: String?

    enum CodingKeys: String, CodingKey {
        case id, username, tag, role
        case avatarUrl = "avatar_url"
        case isBeta = "is_beta"
        case totalMinutes = "total_minutes"
        case topArtists = "top_artists"
        case nowPlaying = "now_playing"
        case customColor = "custom_color"
        case customStatus = "custom_status"
    }
}

struct FlowlyFriendEntry: Identifiable, Equatable {
    let id: String
    let friendshipId: String
    let status: String
    let profile: FlowlyProfile
}

private struct SupabaseAuthSession: Codable {
    let accessToken: String
    let refreshToken: String
    let expiresAt: Double?
    let user: SupabaseAuthUser

    enum CodingKeys: String, CodingKey {
        case accessToken = "access_token"
        case refreshToken = "refresh_token"
        case expiresAt = "expires_at"
        case user
    }
}

private struct SupabaseAuthUser: Codable {
    let id: String
    let email: String?
}

private struct RawFriendship: Codable {
    let id: String
    let userId: String
    let friendId: String
    let status: String

    enum CodingKeys: String, CodingKey {
        case id, status
        case userId = "user_id"
        case friendId = "friend_id"
    }
}

@MainActor
@Observable
final class FlowlyAccountService {
    private let supabaseUrl = "https://vgdypuwsofnunubthwhr.supabase.co"
    private let supabaseAnonKey = "sb_publishable_bfpURwyVAqTujQvn2X7kyg_y0QlPxGC"

    private let sessionKey = "flowly_sb_session_v1"
    private let profileKey = "flowly_sb_profile_v1"

    private(set) var profile: FlowlyProfile?
    private(set) var friends: [FlowlyFriendEntry] = []
    private(set) var isLoading = false
    private(set) var errorMessage: String?

    var privateMode: Bool = UserDefaults.standard.bool(forKey: "flowly_private_mode") {
        didSet {
            UserDefaults.standard.set(privateMode, forKey: "flowly_private_mode")
        }
    }

    private var session: SupabaseAuthSession?
    private var refreshTask: Task<SupabaseAuthSession?, Never>?

    var isSignedIn: Bool {
        session != nil && profile != nil
    }

    var displayUsername: String {
        profile?.username ?? "Гость Flowly"
    }

    var avatarUrl: URL? {
        guard let str = profile?.avatarUrl.trimmingCharacters(in: .whitespacesAndNewlines),
              !str.isEmpty else { return nil }
        return URL(string: str)
    }

    var roleBadge: (label: String, color: Color)? {
        switch profile?.role {
        case "creator": return ("Создатель", Color(red: 0.98, green: 0.75, blue: 0.14))
        case "admin": return ("Админ", Color(red: 0.96, green: 0.25, blue: 0.37))
        case "vip": return ("VIP", Color(red: 0.18, green: 0.83, blue: 0.75))
        case "beta": return ("Тестер", Color(red: 0.38, green: 0.65, blue: 0.98))
        default:
            if profile?.isBeta == true {
                return ("Тестер", Color(red: 0.38, green: 0.65, blue: 0.98))
            }
            return nil
        }
    }

    var roleRingColors: [Color] {
        switch profile?.role {
        case "creator":
            return [Color(red: 0.98, green: 0.75, blue: 0.14), Color(red: 0.96, green: 0.62, blue: 0.04)]
        case "admin":
            return [Color(red: 0.96, green: 0.25, blue: 0.37), Color(red: 0.98, green: 0.44, blue: 0.52)]
        case "vip":
            return [Color(red: 0.18, green: 0.83, blue: 0.75), Color(red: 0.08, green: 0.72, blue: 0.65)]
        case "beta":
            return [Color(red: 0.38, green: 0.65, blue: 0.98), Color(red: 0.23, green: 0.51, blue: 0.96)]
        default:
            return [FlowlyTokens.primary, Color.purple.opacity(0.85)]
        }
    }

    init() {
        restoreFromStorage()
        if session != nil {
            Task {
                await refreshSessionAndProfile()
            }
        }
    }

    private func restoreFromStorage() {
        if let kcData = KeychainHelper.loadData(key: sessionKey),
           let decodedSession = try? JSONDecoder().decode(SupabaseAuthSession.self, from: kcData) {
            self.session = decodedSession
            KeychainHelper.ensureDeviceOnlyAccessibility(key: sessionKey)
        } else if let legacyData = UserDefaults.standard.data(forKey: sessionKey),
                  let decodedSession = try? JSONDecoder().decode(SupabaseAuthSession.self, from: legacyData) {
            // Safe migration: write to Keychain and verify before removing plaintext UserDefaults.
            if KeychainHelper.saveData(key: sessionKey, data: legacyData),
               let verified = KeychainHelper.loadData(key: sessionKey),
               verified == legacyData {
                UserDefaults.standard.removeObject(forKey: sessionKey)
            }
            self.session = decodedSession
        }

        if let pData = UserDefaults.standard.data(forKey: profileKey),
           let decodedProfile = try? JSONDecoder().decode(FlowlyProfile.self, from: pData) {
            self.profile = decodedProfile
        }
    }

    private func persistState() {
        if let session, let sData = try? JSONEncoder().encode(session) {
            _ = KeychainHelper.saveData(key: sessionKey, data: sData)
        } else {
            KeychainHelper.delete(key: sessionKey)
        }
        UserDefaults.standard.removeObject(forKey: sessionKey)

        if let profile, let pData = try? JSONEncoder().encode(profile) {
            UserDefaults.standard.set(pData, forKey: profileKey)
        } else {
            UserDefaults.standard.removeObject(forKey: profileKey)
        }
    }

    private func makeRequest(url: URL, method: String = "GET", accessToken: String? = nil, body: Data? = nil) -> URLRequest {
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.setValue(supabaseAnonKey, forHTTPHeaderField: "apikey")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let accessToken {
            req.setValue("Bearer \(accessToken)", forHTTPHeaderField: "Authorization")
        }
        req.httpBody = body
        return req
    }

    func signIn(email: String, password: String) async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }

        guard let url = URL(string: "\(supabaseUrl)/auth/v1/token?grant_type=password") else { return }
        let payload = ["email": email.trimmingCharacters(in: .whitespacesAndNewlines), "password": password]
        guard let body = try? JSONSerialization.data(withJSONObject: payload) else { return }

        do {
            let (data, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "POST", body: body))
            if let http = resp as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
                errorMessage = "Неверный email или пароль"
                return
            }
            let decoded = try JSONDecoder().decode(SupabaseAuthSession.self, from: data)
            self.session = decoded
            await fetchProfile(userId: decoded.user.id, token: decoded.accessToken)
            await fetchFriends()
            persistState()
        } catch {
            errorMessage = "Ошибка входа: \(error.localizedDescription)"
        }
    }

    func signUp(email: String, password: String, username: String) async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }

        guard let url = URL(string: "\(supabaseUrl)/auth/v1/signup") else { return }
        let payload = ["email": email.trimmingCharacters(in: .whitespacesAndNewlines), "password": password]
        guard let body = try? JSONSerialization.data(withJSONObject: payload) else { return }

        do {
            let (data, resp) = try await URLSession.shared.data(for: makeRequest(url: url, method: "POST", body: body))
            if let http = resp as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
                errorMessage = "Не удалось зарегистрироваться"
                return
            }
            if let decoded = try? JSONDecoder().decode(SupabaseAuthSession.self, from: data) {
                self.session = decoded
                let tag = String(Int.random(in: 1000...9999))
                let cleanName = username.trimmingCharacters(in: .whitespacesAndNewlines)
                let newProfile = FlowlyProfile(
                    id: decoded.user.id,
                    username: cleanName.isEmpty ? "Listener" : cleanName,
                    tag: tag,
                    avatarUrl: "",
                    role: "listener",
                    isBeta: false,
                    totalMinutes: 0,
                    topArtists: [],
                    nowPlaying: nil,
                    customColor: nil,
                    customStatus: nil
                )
                await upsertProfile(newProfile, token: decoded.accessToken)
                self.profile = newProfile
                persistState()
            } else {
                errorMessage = "Подтверди email по ссылке из письма"
            }
        } catch {
            errorMessage = "Ошибка регистрации: \(error.localizedDescription)"
        }
    }

    func signOut() {
        refreshTask?.cancel()
        refreshTask = nil
        session = nil
        profile = nil
        friends = []
        errorMessage = nil
        persistState()
    }

    /// Single-flight JWT refresh to prevent concurrent refresh-token rotation races.
    private func validAccessToken(forceRefresh: Bool = false) async -> String? {
        guard let currentSession = session else { return nil }
        let needsRefresh = forceRefresh || (currentSession.expiresAt.map { Date().timeIntervalSince1970 > $0 - 120 } ?? false)
        if !needsRefresh {
            return currentSession.accessToken
        }

        if let existing = refreshTask {
            return await existing.value?.accessToken
        }

        let refreshToken = currentSession.refreshToken
        let task = Task<SupabaseAuthSession?, Never> { [weak self] in
            guard let self,
                  let url = URL(string: "\(self.supabaseUrl)/auth/v1/token?grant_type=refresh_token"),
                  let body = try? JSONSerialization.data(withJSONObject: ["refresh_token": refreshToken]) else {
                return nil
            }
            guard let (data, resp) = try? await URLSession.shared.data(for: self.makeRequest(url: url, method: "POST", body: body)),
                  let http = resp as? HTTPURLResponse else {
                return nil
            }
            if (200..<300).contains(http.statusCode),
               let refreshed = try? JSONDecoder().decode(SupabaseAuthSession.self, from: data) {
                return refreshed
            }
            if http.statusCode == 400 || http.statusCode == 401 || http.statusCode == 403 {
                await MainActor.run {
                    self.session = nil
                    self.persistState()
                }
            }
            return nil
        }

        refreshTask = task
        let refreshed = await task.value
        refreshTask = nil

        if let refreshed {
            self.session = refreshed
            persistState()
            return refreshed.accessToken
        }
        return forceRefresh ? nil : session?.accessToken
    }

    private func authorizedRequest(url: URL, method: String = "GET", body: Data? = nil, prefer: String? = nil) async -> (Data, HTTPURLResponse)? {
        guard let token = await validAccessToken(forceRefresh: false) else { return nil }
        var req = makeRequest(url: url, method: method, accessToken: token, body: body)
        if let prefer { req.setValue(prefer, forHTTPHeaderField: "Prefer") }

        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else {
            return nil
        }

        // Single controlled retry on 401 after forced single-flight refresh.
        if http.statusCode == 401,
           let freshToken = await validAccessToken(forceRefresh: true) {
            var retryReq = makeRequest(url: url, method: method, accessToken: freshToken, body: body)
            if let prefer { retryReq.setValue(prefer, forHTTPHeaderField: "Prefer") }
            if let (retryData, retryResp) = try? await URLSession.shared.data(for: retryReq),
               let retryHttp = retryResp as? HTTPURLResponse {
                return (retryData, retryHttp)
            }
        }
        return (data, http)
    }

    func refreshSessionAndProfile() async {
        _ = await validAccessToken(forceRefresh: false)
        guard let active = session else { return }
        await fetchProfile(userId: active.user.id, token: active.accessToken)
        await fetchFriends()
        persistState()
    }

    private func fetchProfile(userId: String, token: String) async {
        var components = URLComponents(string: "\(supabaseUrl)/rest/v1/profiles")
        components?.queryItems = [
            URLQueryItem(name: "id", value: "eq.\(userId)"),
            URLQueryItem(name: "select", value: "*")
        ]
        guard let url = components?.url else { return }

        if let (data, http) = await authorizedRequest(url: url),
           (200..<300).contains(http.statusCode),
           let profiles = try? JSONDecoder().decode([FlowlyProfile].self, from: data),
           let first = profiles.first {
            self.profile = first
        } else if session != nil {
            // Fallback for immediate post-login call when token was just received
            if let (data, _) = try? await URLSession.shared.data(for: makeRequest(url: url, accessToken: token)),
               let profiles = try? JSONDecoder().decode([FlowlyProfile].self, from: data),
               let first = profiles.first {
                self.profile = first
            }
        }
    }

    private func upsertProfile(_ profile: FlowlyProfile, token: String) async {
        guard let url = URL(string: "\(supabaseUrl)/rest/v1/profiles"),
              let body = try? JSONEncoder().encode(profile) else { return }
        var req = makeRequest(url: url, method: "POST", accessToken: token, body: body)
        req.setValue("resolution=merge-duplicates", forHTTPHeaderField: "Prefer")
        _ = try? await URLSession.shared.data(for: req)
    }

    func updateProfile(username: String, avatarUrl: String, customStatus: String) async {
        guard let active = session, var updated = profile else { return }
        isLoading = true
        defer { isLoading = false }

        updated.username = username.trimmingCharacters(in: .whitespacesAndNewlines)
        updated.avatarUrl = avatarUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedStatus = customStatus.trimmingCharacters(in: .whitespacesAndNewlines)
        updated.customStatus = trimmedStatus.isEmpty ? nil : trimmedStatus

        var components = URLComponents(string: "\(supabaseUrl)/rest/v1/profiles")
        components?.queryItems = [URLQueryItem(name: "id", value: "eq.\(active.user.id)")]
        guard let url = components?.url else { return }

        let patch: [String: Any?] = [
            "username": updated.username,
            "avatar_url": updated.avatarUrl,
            "custom_status": updated.customStatus
        ]
        let compact = patch.compactMapValues { $0 }
        guard let body = try? JSONSerialization.data(withJSONObject: compact) else { return }

        if let (_, http) = await authorizedRequest(url: url, method: "PATCH", body: body),
           (200..<300).contains(http.statusCode) {
            self.profile = updated
            persistState()
        }
    }

    func fetchFriends() async {
        guard let active = session else { return }
        let uid = active.user.id
        var fComponents = URLComponents(string: "\(supabaseUrl)/rest/v1/friendships")
        fComponents?.queryItems = [
            URLQueryItem(name: "or", value: "(user_id.eq.\(uid),friend_id.eq.\(uid))"),
            URLQueryItem(name: "select", value: "id,user_id,friend_id,status")
        ]
        guard let url = fComponents?.url,
              let (data, http) = await authorizedRequest(url: url),
              (200..<300).contains(http.statusCode),
              let rows = try? JSONDecoder().decode([RawFriendship].self, from: data) else { return }

        let accepted = rows.filter { $0.status == "accepted" }
        let otherIds = accepted.map { $0.userId == uid ? $0.friendId : $0.userId }
        guard !otherIds.isEmpty else {
            self.friends = []
            return
        }

        let joinedIds = otherIds.joined(separator: ",")
        var pComponents = URLComponents(string: "\(supabaseUrl)/rest/v1/profiles")
        pComponents?.queryItems = [
            URLQueryItem(name: "id", value: "in.(\(joinedIds))"),
            URLQueryItem(name: "select", value: "*")
        ]
        guard let profilesUrl = pComponents?.url,
              let (pData, pHttp) = await authorizedRequest(url: profilesUrl),
              (200..<300).contains(pHttp.statusCode),
              let profiles = try? JSONDecoder().decode([FlowlyProfile].self, from: pData) else { return }

        let byId = Dictionary(uniqueKeysWithValues: profiles.map { ($0.id, $0) })
        self.friends = accepted.compactMap { row in
            let otherId = row.userId == uid ? row.friendId : row.userId
            guard let friendProfile = byId[otherId] else { return nil }
            return FlowlyFriendEntry(id: otherId, friendshipId: row.id, status: row.status, profile: friendProfile)
        }
    }
}
