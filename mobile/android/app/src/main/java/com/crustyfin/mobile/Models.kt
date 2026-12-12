package com.crustyfin.mobile

import kotlinx.serialization.Serializable

@Serializable
data class Session(
    val serverUrl: String,
    val userId: String,
    val username: String,
    val token: String,
    val serverName: String? = null,
    val serverId: String? = null,
    val primaryImageTag: String? = null,
    val localUrl: String? = null,
    val remoteUrl: String? = null,
    val avatarUrl: String? = null,
)

@Serializable
data class LibraryView(
    val id: String,
    val name: String,
    val collectionType: String? = null,
)

@Serializable
data class MediaItem(
    val id: String,
    val title: String,
    val seriesTitle: String? = null,
    val seriesId: String? = null,
    val seasonId: String? = null,
    val seasonNumber: Int? = null,
    val episodeNumber: Int? = null,
    val albumArtist: String? = null,
    val year: Int = 0,
    val rating: String = "",
    val resolution: String = "",
    val audioCodec: String = "",
    val durationMinutes: Long = 0,
    val playbackPositionSeconds: Long? = null,
    val totalDurationSeconds: Long? = null,
    val overview: String = "",
    val tagline: String? = null,
    val originalTitle: String? = null,
    val genres: List<String> = emptyList(),
    val backdropUrl: String = "",
    val posterUrl: String = "",
    val thumbUrl: String? = null,
    val logoUrl: String? = null,
    val isPlayed: Boolean? = null,
    val isFavorite: Boolean? = null,
    val mediaType: String? = null,
    val communityRating: Float? = null,
    val officialRating: String? = null,
    val premiereDate: String? = null,
    val album: String? = null,
    val albumId: String? = null,
    val artists: List<String>? = null,
    val childCount: Int? = null,
) {
    val displayTitle: String
        get() = seriesTitle?.takeIf { it.isNotBlank() }?.let { series ->
            if (seasonNumber != null && episodeNumber != null) {
                "$series S%02dE%02d".format(seasonNumber, episodeNumber)
            } else {
                series
            }
        } ?: title

    val imageUrl: String
        get() = thumbUrl?.takeIf { it.isNotBlank() } ?: posterUrl.takeIf { it.isNotBlank() } ?: backdropUrl

    val isPlayable: Boolean
        get() = when (mediaType?.lowercase()) {
            "movie", "episode", "audio", "video", "musicvideo" -> true
            else -> false
        }

    val progress: Float?
        get() {
            val position = playbackPositionSeconds ?: return null
            val duration = totalDurationSeconds ?: return null
            if (duration <= 0) return null
            return (position.toFloat() / duration.toFloat()).coerceIn(0f, 1f)
        }
}

@Serializable
data class SeasonItem(
    val id: String,
    val name: String,
    val seriesId: String,
    val seriesName: String? = null,
    val seasonNumber: Int = 0,
    val overview: String? = null,
    val posterUrl: String? = null,
    val backdropUrl: String? = null,
    val isPlayed: Boolean? = null,
    val episodeCount: Int? = null,
)

@Serializable
data class LatestSection(
    val libraryId: String,
    val libraryName: String,
    val collectionType: String? = null,
    val items: List<MediaItem> = emptyList(),
)

@Serializable
data class HomeResponse(
    val libraries: List<LibraryView> = emptyList(),
    val resume: List<MediaItem> = emptyList(),
    val nextUp: List<MediaItem> = emptyList(),
    val latest: List<LatestSection> = emptyList(),
)

@Serializable
data class ItemsResponse(
    val items: List<MediaItem> = emptyList(),
)

@Serializable
data class DetailsResponse(
    val item: MediaItem,
    val seasons: List<SeasonItem> = emptyList(),
    val children: List<MediaItem> = emptyList(),
)

@Serializable
data class PlaybackResponse(
    val item: MediaItem,
    val mediaSourceId: String? = null,
    val playSessionId: String? = null,
    val streamUrl: String,
    val transcodingUrl: String,
    val authenticatedStreamUrl: String,
    val authenticatedTranscodingUrl: String,
    val authorizationHeader: String,
    val startPositionSeconds: Long = 0,
    val isAudio: Boolean = false,
)
