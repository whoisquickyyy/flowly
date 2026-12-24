import CryptoKit
import Foundation

enum AuthSessionState: Equatable {
    case guest
    case restoringSession
    case cachedAwaitingValidation
    case authenticated
    case offlineAuthenticated
    case expiredOrRevoked

    var isAuthorizedForUI: Bool {
        switch self {
        case .cachedAwaitingValidation, .authenticated, .offlineAuthenticated:
            return true
        case .guest, .restoringSession, .expiredOrRevoked:
            return false
        }
    }

    var isRestoringOrCached: Bool {
        switch self {
        case .restoringSession, .cachedAwaitingValidation, .authenticated, .offlineAuthenticated:
            return true
        case .guest, .expiredOrRevoked:
            return false
        }
    }
}

struct PersistedTrack: Codable {
    let id: String
    let title: String
    let artist: String
    let album: String
    let artworkUrl: String
    let durationSec: UInt32
    let genre: String?
    let releaseYear: UInt16?
    let externalUrl: String
    let accentColor: String
    let isAi: Bool
    let hasCleanVersion: Bool
    let backgroundVideoUrl: String?
    let isAvailable: Bool?

    init(_ t: FfiTrack) {
        self.id = t.id
        self.title = t.title
        self.artist = t.artist
        self.album = t.album
        self.artworkUrl = t.artworkUrl
        self.durationSec = t.durationSec
        self.genre = t.genre
        self.releaseYear = t.releaseYear
        self.externalUrl = t.externalUrl
        self.accentColor = t.accentColor
        self.isAi = t.isAi
        self.hasCleanVersion = t.hasCleanVersion
        self.backgroundVideoUrl = t.backgroundVideoUrl
        self.isAvailable = t.isAvailable
    }

    func toFfi() -> FfiTrack {
        FfiTrack(
            id: id,
            title: title,
            artist: artist,
            album: album,
            artworkUrl: artworkUrl,
            durationSec: durationSec,
            genre: genre,
            releaseYear: releaseYear,
            externalUrl: externalUrl,
            accentColor: accentColor,
            isAi: isAi,
            hasCleanVersion: hasCleanVersion,
            backgroundVideoUrl: backgroundVideoUrl,
            isAvailable: isAvailable ?? true
        )
    }
}

struct PersistedPlaylist: Codable {
    let id: String
    let title: String
    let description: String?
    let artworkUrl: String?
    let tracks: [PersistedTrack]
    let ownerName: String?
    let ownerUid: String?
    let kind: String?
    let revision: UInt32?
    let isOwn: Bool?

    init(_ p: FfiPlaylist) {
        self.id = p.id
        self.title = p.title
        self.description = p.description
        self.artworkUrl = p.artworkUrl
        self.tracks = Array(p.tracks.prefix(40)).map(PersistedTrack.init)
        self.ownerName = p.ownerName
        self.ownerUid = p.ownerUid
        self.kind = p.kind
        self.revision = p.revision
        self.isOwn = p.isOwn
    }

    func toFfi() -> FfiPlaylist {
        FfiPlaylist(
            id: id,
            title: title,
            description: description,
            artworkUrl: artworkUrl,
            tracks: tracks.map { $0.toFfi() },
            ownerName: ownerName,
            ownerUid: ownerUid,
            kind: kind,
            revision: revision,
            isOwn: isOwn ?? false
        )
    }
}

struct HomeLibrarySnapshot: Codable {
    static let currentSchemaVersion = 2

    let schemaVersion: Int
    let accountIdHash: String
    let accountName: String?
    let savedAt: TimeInterval
    let totalLikedCount: Int
    let isLikedPartial: Bool
    let likedTracks: [PersistedTrack]
    let likedTrackIds: [String]
    let orderedLikedTrackIds: [String]?
    let playlists: [PersistedPlaylist]
    let chartTracks: [PersistedTrack]
}

enum HomeSnapshotStore {
    private static let activeAccountKeyDefaultsKey = "flowly_active_account_key"
    private static let tokenUidMapDefaultsKey = "flowly_token_uid_map"

    static func tokenHash(for token: String) -> String {
        let digest = SHA256.hash(data: Data(token.utf8))
        return digest.prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    static func stableAccountKey(uid: UInt64) -> String {
        "ym_uid_\(uid)"
    }

    static func providerUid(forTokenHash hash: String) -> UInt64? {
        guard let map = UserDefaults.standard.dictionary(forKey: tokenUidMapDefaultsKey) as? [String: NSNumber],
              let num = map[hash] else {
            return nil
        }
        return num.uint64Value
    }

    static func setProviderUid(_ uid: UInt64, forTokenHash hash: String) {
        var map = UserDefaults.standard.dictionary(forKey: tokenUidMapDefaultsKey) as? [String: NSNumber] ?? [:]
        map[hash] = NSNumber(value: uid)
        UserDefaults.standard.set(map, forKey: tokenUidMapDefaultsKey)
    }

    static var lastActiveAccountKey: String? {
        get { UserDefaults.standard.string(forKey: activeAccountKeyDefaultsKey) }
        set {
            if let newValue {
                UserDefaults.standard.set(newValue, forKey: activeAccountKeyDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: activeAccountKeyDefaultsKey)
            }
        }
    }

    private static func snapshotURL(for accountKey: String) -> URL {
        let fm = FileManager.default
        let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        var dir = appSupport.appendingPathComponent("flowly/snapshots", isDirectory: true)
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? dir.setResourceValues(values)
        return dir.appendingPathComponent("home_\(accountKey).json")
    }

    static func load(for accountKey: String) -> HomeLibrarySnapshot? {
        let url = snapshotURL(for: accountKey)
        guard let data = try? Data(contentsOf: url),
              let snapshot = try? JSONDecoder().decode(HomeLibrarySnapshot.self, from: data),
              snapshot.schemaVersion == HomeLibrarySnapshot.currentSchemaVersion,
              snapshot.accountIdHash == accountKey else {
            return nil
        }
        return snapshot
    }

    static func save(
        accountKey: String,
        accountName: String?,
        likedTracks: [FfiTrack],
        totalLikedCount: Int,
        isLikedPartial: Bool,
        likedTrackIds: Set<String>,
        orderedLikedTrackIds: [String] = [],
        playlists: [FfiPlaylist],
        chartTracks: [FfiTrack]
    ) {
        let cappedLiked = Array(likedTracks.prefix(150)).map(PersistedTrack.init)
        let effectiveTotal = max(totalLikedCount, orderedLikedTrackIds.count, likedTracks.count)
        let partialFlag = isLikedPartial || (effectiveTotal > cappedLiked.count)
        let snapshot = HomeLibrarySnapshot(
            schemaVersion: HomeLibrarySnapshot.currentSchemaVersion,
            accountIdHash: accountKey,
            accountName: accountName,
            savedAt: Date().timeIntervalSince1970,
            totalLikedCount: effectiveTotal,
            isLikedPartial: partialFlag,
            likedTracks: cappedLiked,
            likedTrackIds: Array(likedTrackIds.prefix(5000)),
            orderedLikedTrackIds: Array(orderedLikedTrackIds.prefix(20000)),
            playlists: Array(playlists.prefix(60)).map(PersistedPlaylist.init),
            chartTracks: Array(chartTracks.prefix(50)).map(PersistedTrack.init)
        )
        let url = snapshotURL(for: accountKey)
        Task.detached(priority: .utility) {
            if let data = try? JSONEncoder().encode(snapshot) {
                try? data.write(to: url, options: .atomic)
            }
        }
    }

    static func clear(for accountKey: String) {
        let url = snapshotURL(for: accountKey)
        try? FileManager.default.removeItem(at: url)
    }
}
