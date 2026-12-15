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
            backgroundVideoUrl: backgroundVideoUrl
        )
    }
}

struct PersistedPlaylist: Codable {
    let id: String
    let kind: UInt64
    let ownerUid: UInt64
    let title: String
    let trackCount: UInt32
    let artworkUrl: String?
    let tracks: [PersistedTrack]

    init(_ p: FfiPlaylist) {
        self.id = p.id
        self.kind = p.kind
        self.ownerUid = p.ownerUid
        self.title = p.title
        self.trackCount = p.trackCount
        self.artworkUrl = p.artworkUrl
        self.tracks = Array(p.tracks.prefix(40)).map(PersistedTrack.init)
    }

    func toFfi() -> FfiPlaylist {
        FfiPlaylist(
            id: id,
            kind: kind,
            ownerUid: ownerUid,
            title: title,
            trackCount: trackCount,
            artworkUrl: artworkUrl,
            tracks: tracks.map { $0.toFfi() }
        )
    }
}

struct HomeLibrarySnapshot: Codable {
    static let currentSchemaVersion = 1

    let schemaVersion: Int
    let accountIdHash: String
    let accountName: String?
    let savedAt: TimeInterval
    let likedTracks: [PersistedTrack]
    let likedTrackIds: [String]
    let playlists: [PersistedPlaylist]
    let chartTracks: [PersistedTrack]
}

enum HomeSnapshotStore {
    private static let activeAccountHashKey = "flowly_active_account_hash"

    static func accountHash(for token: String) -> String {
        let digest = SHA256.hash(data: Data(token.utf8))
        return digest.prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    static var lastActiveAccountHash: String? {
        get { UserDefaults.standard.string(forKey: activeAccountHashKey) }
        set {
            if let newValue {
                UserDefaults.standard.set(newValue, forKey: activeAccountHashKey)
            } else {
                UserDefaults.standard.removeObject(forKey: activeAccountHashKey)
            }
        }
    }

    private static func snapshotURL(for accountHash: String) -> URL {
        let fm = FileManager.default
        let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        let dir = appSupport.appendingPathComponent("flowly/snapshots", isDirectory: true)
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("home_\(accountHash).json")
    }

    static func load(for accountHash: String) -> HomeLibrarySnapshot? {
        let url = snapshotURL(for: accountHash)
        guard let data = try? Data(contentsOf: url),
              let snapshot = try? JSONDecoder().decode(HomeLibrarySnapshot.self, from: data),
              snapshot.schemaVersion == HomeLibrarySnapshot.currentSchemaVersion,
              snapshot.accountIdHash == accountHash else {
            return nil
        }
        return snapshot
    }

    static func save(
        accountHash: String,
        accountName: String?,
        likedTracks: [FfiTrack],
        likedTrackIds: Set<String>,
        playlists: [FfiPlaylist],
        chartTracks: [FfiTrack]
    ) {
        let snapshot = HomeLibrarySnapshot(
            schemaVersion: HomeLibrarySnapshot.currentSchemaVersion,
            accountIdHash: accountHash,
            accountName: accountName,
            savedAt: Date().timeIntervalSince1970,
            likedTracks: Array(likedTracks.prefix(150)).map(PersistedTrack.init),
            likedTrackIds: Array(likedTrackIds.prefix(5000)),
            playlists: Array(playlists.prefix(60)).map(PersistedPlaylist.init),
            chartTracks: Array(chartTracks.prefix(50)).map(PersistedTrack.init)
        )
        let url = snapshotURL(for: accountHash)
        Task.detached(priority: .utility) {
            if let data = try? JSONEncoder().encode(snapshot) {
                try? data.write(to: url, options: .atomic)
            }
        }
    }

    static func clear(for accountHash: String) {
        let url = snapshotURL(for: accountHash)
        try? FileManager.default.removeItem(at: url)
    }
}
