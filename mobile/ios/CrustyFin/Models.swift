import Foundation

struct Session: Codable, Hashable {
    var serverUrl: String
    var userId: String
    var username: String
    var token: String
    var serverName: String?
    var serverId: String?
    var primaryImageTag: String?
    var localUrl: String?
    var remoteUrl: String?
    var avatarUrl: String?
}

struct InitializeResponse: Codable {
    var apiVersion: Int
    var deviceId: String
}

struct LibraryViewItem: Codable, Hashable, Identifiable {
    var id: String
    var name: String
    var collectionType: String?
}

struct MediaItem: Codable, Hashable, Identifiable {
    var id: String
    var title: String
    var seriesTitle: String?
    var seriesId: String?
    var seasonId: String?
    var seasonNumber: Int?
    var episodeNumber: Int?
    var albumArtist: String?
    var year: Int
    var rating: String
    var resolution: String
    var audioCodec: String
    var durationMinutes: Int
    var playbackPositionSeconds: Int?
    var totalDurationSeconds: Int?
    var overview: String
    var tagline: String?
    var originalTitle: String?
    var genres: [String]
    var backdropUrl: String
    var posterUrl: String
    var thumbUrl: String?
    var logoUrl: String?
    var isPlayed: Bool?
    var isFavorite: Bool?
    var mediaType: String?
    var communityRating: Float?
    var officialRating: String?
    var premiereDate: String?
    var album: String?
    var albumId: String?
    var artists: [String]?
    var childCount: Int?

    var displayTitle: String {
        if let seriesTitle, !seriesTitle.isEmpty {
            if let seasonNumber, let episodeNumber {
                return String(format: "%@ S%02dE%02d", seriesTitle, seasonNumber, episodeNumber)
            }
            return seriesTitle
        }
        return title
    }

    var imageURL: URL? {
        let raw = thumbUrl?.isEmpty == false ? thumbUrl! : (!posterUrl.isEmpty ? posterUrl : backdropUrl)
        return URL(string: raw)
    }

    var backdropURL: URL? {
        URL(string: backdropUrl.isEmpty ? (thumbUrl ?? posterUrl) : backdropUrl)
    }

    var isPlayable: Bool {
        guard let kind = mediaType?.lowercased() else { return false }
        return ["movie", "episode", "audio", "video", "musicvideo"].contains(kind)
    }

    var progress: Double? {
        guard let playbackPositionSeconds, let totalDurationSeconds, totalDurationSeconds > 0 else { return nil }
        return min(1, max(0, Double(playbackPositionSeconds) / Double(totalDurationSeconds)))
    }

    var metadataLine: String {
        [
            year > 0 ? String(year) : nil,
            officialRating,
            resolution.isEmpty ? nil : resolution,
            durationMinutes > 0 ? "\(durationMinutes) min" : nil,
        ].compactMap { $0 }.joined(separator: "  •  ")
    }
}

struct SeasonItem: Codable, Hashable, Identifiable {
    var id: String
    var name: String
    var seriesId: String
    var seriesName: String?
    var seasonNumber: Int
    var overview: String?
    var posterUrl: String?
    var backdropUrl: String?
    var isPlayed: Bool?
    var episodeCount: Int?
}

struct LatestSection: Codable, Hashable {
    var libraryId: String
    var libraryName: String
    var collectionType: String?
    var items: [MediaItem]
}

struct HomeResponse: Codable {
    var libraries: [LibraryViewItem]
    var resume: [MediaItem]
    var nextUp: [MediaItem]
    var latest: [LatestSection]
}

struct ItemsResponse: Codable {
    var items: [MediaItem]
}

struct DetailsResponse: Codable {
    var item: MediaItem
    var seasons: [SeasonItem]
    var children: [MediaItem]
}

struct PlaybackResponse: Codable, Hashable {
    var item: MediaItem
    var mediaSourceId: String?
    var playSessionId: String?
    var streamUrl: String
    var transcodingUrl: String
    var authenticatedStreamUrl: String
    var authenticatedTranscodingUrl: String
    var authorizationHeader: String
    var startPositionSeconds: Int
    var isAudio: Bool
}

struct EmptyResponse: Codable {
    var updated: Bool?
    var reported: Bool?
    var loggedOut: Bool?
}

enum Route: Hashable {
    case library(LibraryViewItem)
    case details(MediaItem)
    case player(PlaybackResponse)
}
