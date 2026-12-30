package io.github.denindavis01.crustyfin.player

import android.app.ActivityManager
import android.content.Context
import android.graphics.Color
import android.util.Log
import android.view.SurfaceView
import androidx.annotation.OptIn
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.getSystemService
import androidx.core.content.res.ResourcesCompat
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.text.Cue
import androidx.media3.common.text.CueGroup
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.DefaultRenderersFactory.EXTENSION_RENDERER_MODE_ON
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.source.LoadEventInfo
import androidx.media3.exoplayer.source.MediaLoadData
import androidx.media3.session.MediaSession
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.SubtitleView
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.NowPlaying
import io.github.denindavis01.crustyfin.core.PlayStream
import io.github.denindavis01.crustyfin.core.PlayTrack
import io.github.denindavis01.crustyfin.core.SubtitleLook
import io.github.denindavis01.crustyfin.core.SubtitleWay
import java.io.IOException
import java.util.UUID
import kotlin.math.roundToInt
import okhttp3.OkHttpClient

private const val MB = 1024 * 1024

/** The usual height of subtitles, as part of the picture's. */
private const val TEXT_HEIGHT = 0.052f

/** Failures of a subtitle file before the viewer is told. */
private const val TEXT_TRIES = 3

/** The lower part of the picture that the controls cover. */
private const val CONTROLS_HEIGHT = 0.24f

/** Subtitles with a place of their own, which the view's padding doesn't move. */
@OptIn(UnstableApi::class)
internal fun Cue.above(limit: Float): Cue {
    if (line == Cue.DIMEN_UNSET || lineType != Cue.LINE_TYPE_FRACTION) return this
    val height = bitmapHeight.takeIf { it != Cue.DIMEN_UNSET } ?: 0f
    val below = when (lineAnchor) {
        Cue.ANCHOR_TYPE_END -> 0f
        Cue.ANCHOR_TYPE_MIDDLE -> height / 2
        else -> height
    }
    return if (line + below <= limit) this else buildUpon().setLine(limit - below, Cue.LINE_TYPE_FRACTION).build()
}

/** Styled subtitles have a size of their own. The chosen one makes it larger or smaller, as on the desktop. */
@OptIn(UnstableApi::class)
internal fun Cue.scaled(by: Float): Cue =
    if (by == 1f || textSizeType == Cue.TYPE_UNSET) this else buildUpon().setTextSize(textSize * by, textSizeType).build()

/** The tracks of one [type] in the order of the file. The player has them by what decodes them, but counts them in that order. */
@OptIn(UnstableApi::class)
internal fun Tracks.asInFile(type: Int) =
    groups.filter { it.type == type }.sortedBy { it.mediaTrackGroup.id.substringAfterLast(':').toIntOrNull() ?: 0 }

/** Media3's player, with the system's media controls. */
@OptIn(UnstableApi::class)
class ExoEngine(private val context: Context, http: OkHttpClient) : VideoEngine, Player.Listener {
    override var listener: VideoEngine.Listener? = null
    // What the device can't decode itself, android/ffmpeg does.
    private val player = ExoPlayer.Builder(context, DefaultRenderersFactory(context).setExtensionRendererMode(EXTENSION_RENDERER_MODE_ON))
        .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(context, OkHttpDataSource.Factory(http)), FileReaders()))
        .setLoadControl(DefaultLoadControl.Builder().setTargetBufferBytes(context.bufferBytes()).build())
        .setAudioAttributes(
            AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
            /* handleAudioFocus = */ true,
        )
        .setHandleAudioBecomingNoisy(true)
        .setWakeMode(C.WAKE_MODE_NONE)
        .build()
    private val session = MediaSession.Builder(context, player)
        .setId(UUID.randomUUID().toString())
        .setCallback(OnlyControls)
        .build()
    private var playing: NowPlaying? = null
    private var stream: PlayStream? = null
    override var shape by mutableFloatStateOf(16f / 9f)
        private set
    private var cues by mutableStateOf(emptyList<Cue>())

    private var textFailures = 0

    init {
        player.addListener(this)
        player.addAnalyticsListener(
            object : AnalyticsListener {
                // The player tries a subtitle file again and again, and says so nowhere else.
                override fun onLoadError(
                    time: AnalyticsListener.EventTime, load: LoadEventInfo, data: MediaLoadData, error: IOException, wasCanceled: Boolean,
                ) {
                    if (load.dataSpec.uri.toString() !in separateTexts()) return
                    if (++textFailures == TEXT_TRIES) listener?.onStopped(Trouble.SUBTITLES)
                }
            },
        )
    }

    override val position get() = player.currentPosition
    override val duration get() = player.duration.coerceAtLeast(0)
    override val buffered get() = player.bufferedPosition

    override fun open(playing: NowPlaying, stream: PlayStream, from: Long) {
        this.playing = playing
        this.stream = stream
        val about = MediaMetadata.Builder().setTitle(playing.title).setArtist(playing.subtitle).build()
        val item = MediaItem.Builder().setUri(stream.url).setMediaMetadata(about)
        if (stream.converted) item.setMimeType(MimeTypes.APPLICATION_M3U8)
        item.setSubtitleConfigurations(
            stream.subtitles.mapNotNull { source ->
                val way = source.way as? SubtitleWay.Separate ?: return@mapNotNull null
                MediaItem.SubtitleConfiguration.Builder(way.url.toUri()).setId(separateId(source.index)).setMimeType(way.mime).build()
            },
        )
        cues = emptyList()
        textFailures = 0
        select(Tracks.EMPTY)
        player.setMediaItem(item.build(), from)
        player.prepare()
    }

    override fun choose(stream: PlayStream) {
        textFailures = 0
        this.stream = stream
        select(player.currentTracks)
    }

    override fun play() = player.play()
    override fun pause() = player.pause()
    override fun seekTo(position: Long) = player.seekTo(position)
    override fun retry() = player.prepare()

    /** Plays without sound, whatever the device's volume. */
    fun silence(on: Boolean) {
        player.volume = if (on) 0f else 1f
    }

    override fun release() {
        listener = null
        session.release()
        player.release()
    }

    private fun separateTexts() = stream?.subtitles.orEmpty().mapNotNull { (it.way as? SubtitleWay.Separate)?.url }

    private fun separateId(index: Int) = "separate-$index"

    /** Puts the wanted tracks in place of those the player would take. */
    private fun select(tracks: Tracks) {
        val stream = stream ?: return
        val playing = playing ?: return
        val sounds = tracks.asInFile(C.TRACK_TYPE_AUDIO)
        val texts = tracks.asInFile(C.TRACK_TYPE_TEXT)
        val sound = if (stream.converted) null else sounds.at(playing.audio, stream.audio)
        val text = when (stream.subtitles.find { it.index == stream.subtitle }?.way) {
            is SubtitleWay.Separate -> texts.find { it.id.endsWith(separateId(stream.subtitle!!)) }
            is SubtitleWay.InFile -> texts.filterNot { ":separate-" in it.id }.at(playing.subtitles, stream.subtitle)
            else -> null
        }
        val before = player.trackSelectionParameters
        val wanted = before.buildUpon().clearOverrides().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, text == null)
        listOfNotNull(sound, text).forEach { wanted.addOverride(TrackSelectionOverride(it.mediaTrackGroup, 0)) }
        val after = wanted.build()
        if (after != before) player.trackSelectionParameters = after
    }

    private val Tracks.Group.id get() = getTrackFormat(0).id.orEmpty()

    /** The player's group for the file's track [index]: at the same place, if both see as many. */
    private fun List<Tracks.Group>.at(tracks: List<PlayTrack>, index: Int?): Tracks.Group? {
        val inFile = tracks.filter { it.place != null }
        val track = inFile.find { it.index == index } ?: return null
        if (size == inFile.size) return this[track.place!!.toInt()]
        val language = track.language?.let(Util::normalizeLanguageCode)
        return find { it.getTrackFormat(0).language?.let(Util::normalizeLanguageCode) == language } ?: firstOrNull()
    }

    override fun onTracksChanged(tracks: Tracks) {
        select(tracks)
        val stream = stream ?: return
        // When a stream of the usual quality doesn't play either, nothing will.
        if ((stream.converted && stream.limit == null) || tracks.isEmpty) return
        // The player would go on without a picture, or without sound.
        val cannot = listOf(C.TRACK_TYPE_VIDEO, C.TRACK_TYPE_AUDIO).any { type ->
            val groups = tracks.groups.filter { it.type == type }
            val used = groups.filter { it.isSelected }.ifEmpty { groups }
            used.isNotEmpty() && used.none { it.isSupported(/* allowExceedsCapabilities = */ true) }
        }
        if (cannot) {
            player.stop()
            listener?.onStopped(Trouble.FORMAT)
        }
    }

    override fun onRenderedFirstFrame() {
        listener?.onPicture()
    }

    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
        listener?.onPaused(!playWhenReady)
    }

    override fun onPlaybackStateChanged(state: Int) {
        when (state) {
            Player.STATE_BUFFERING -> listener?.onWaiting(true)
            Player.STATE_READY -> listener?.onWaiting(false)
            Player.STATE_ENDED -> listener?.onEnded()
        }
    }

    override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
        if (reason == Player.DISCONTINUITY_REASON_SEEK) listener?.onSeeked()
    }

    override fun onVideoSizeChanged(size: VideoSize) {
        if (size.width > 0 && size.height > 0) shape = size.width * size.pixelWidthHeightRatio / size.height
    }

    override fun onCues(group: CueGroup) {
        cues = group.cues
    }

    override fun onPlayerError(error: PlaybackException) {
        Log.w("crustyfin", "The video stopped: ${error.errorCodeName}", error)
        val asked = generateSequence<Throwable>(error) { it.cause }
            .filterIsInstance<HttpDataSource.HttpDataSourceException>().firstOrNull()?.dataSpec?.uri?.toString()
        listener?.onStopped(
            when {
                asked != null && asked in separateTexts() -> Trouble.SUBTITLES
                error.errorCode in 2000..2999 -> Trouble.CONNECTION
                else -> Trouble.FORMAT
            },
        )
    }

    @Composable
    override fun Picture(modifier: Modifier, raised: Boolean, zoom: () -> Float) = Box(modifier, Alignment.Center) {
        Box(Modifier.aspectRatio(shape)) {
            AndroidView(
                { SurfaceView(it).also(player::setVideoSurfaceView) },
                Modifier.matchParentSize().enlarged(zoom),
                onRelease = player::clearVideoSurfaceView,
            )
            val sized = cues.map { it.scaled(playing?.look?.scale ?: 1f) }
            val shown = if (raised) sized.map { it.above(1 - CONTROLS_HEIGHT) } else sized
            AndroidView(::SubtitleView, Modifier.matchParentSize()) { view ->
                playing?.look?.let { view.dress(it) }
                view.setBottomPaddingFraction(if (raised) CONTROLS_HEIGHT else SubtitleView.DEFAULT_BOTTOM_PADDING_FRACTION)
                view.setCues(shown)
            }
        }
    }

    /** Larger from its middle, beyond the edges of its place. */
    private fun Modifier.enlarged(times: () -> Float) = layout { video, room ->
        val (width, height) = room.maxWidth to room.maxHeight
        val by = times()
        val larger = video.measure(Constraints.fixed((width * by).roundToInt(), (height * by).roundToInt()))
        layout(width, height) { larger.place((width - larger.width) / 2, (height - larger.height) / 2) }
    }

    private fun SubtitleView.dress(look: SubtitleLook) {
        if (tag == look) return
        tag = look
        val edge = when {
            look.outline -> CaptionStyleCompat.EDGE_TYPE_OUTLINE
            look.shadow -> CaptionStyleCompat.EDGE_TYPE_DROP_SHADOW
            else -> CaptionStyleCompat.EDGE_TYPE_NONE
        }
        val font = ResourcesCompat.getFont(context, R.font.outfit_600)
        setStyle(CaptionStyleCompat(look.color.toInt(), look.boxColor.toInt(), Color.TRANSPARENT, edge, Color.BLACK, font))
        setFractionalTextSize(TEXT_HEIGHT * look.scale)
    }
}

/** Others, such as the system's media controls, may play, pause and seek, but not choose what plays. */
@OptIn(UnstableApi::class)
private object OnlyControls : MediaSession.Callback {
    private val commands = Player.Commands.Builder().addAll(
        Player.COMMAND_PLAY_PAUSE, Player.COMMAND_SEEK_BACK, Player.COMMAND_SEEK_FORWARD,
        Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, Player.COMMAND_GET_CURRENT_MEDIA_ITEM, Player.COMMAND_GET_TIMELINE,
        Player.COMMAND_GET_METADATA, Player.COMMAND_GET_AUDIO_ATTRIBUTES,
    ).build()

    override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult =
        MediaSession.ConnectionResult.AcceptedResultBuilder(session, controller).setAvailablePlayerCommands(commands).build()
}

/** What is loaded ahead is in the app's own memory, of which small TVs give little. */
private fun Context.bufferBytes(): Int = ((getSystemService<ActivityManager>()?.memoryClass ?: 128) * MB / 3).coerceIn(32 * MB, 128 * MB)
