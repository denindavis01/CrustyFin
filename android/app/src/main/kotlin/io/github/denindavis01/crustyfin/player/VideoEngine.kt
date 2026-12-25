package io.github.denindavis01.crustyfin.player

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import io.github.denindavis01.crustyfin.core.NowPlaying
import io.github.denindavis01.crustyfin.core.PlayStream

/** Why a video stopped. */
enum class Trouble {
    /** The server can't be reached, or won't send it. */
    CONNECTION,

    /** Only the subtitle file. The video itself may play on. */
    SUBTITLES,

    /** This device can't play it. */
    FORMAT,
}

/** Plays video for [PlayerModel]. Positions are in milliseconds. */
interface VideoEngine {
    var listener: Listener?
    val position: Long

    /** 0 until it is known. */
    val duration: Long
    val buffered: Long

    /** The picture's width by its height. A change of it is drawn again. */
    val shape: Float

    /** Loads a video. It plays at once unless it was paused. */
    fun open(playing: NowPlaying, stream: PlayStream, from: Long)

    /** Switches to the tracks in [stream] without loading it again. */
    fun choose(stream: PlayStream)
    fun play()
    fun pause()
    fun seekTo(position: Long)

    /** Goes on where it stopped with a [Trouble]. */
    fun retry()
    fun release()

    /**
     * The video with its subtitles, in its own shape. [raised]: the controls cover its lower part. The video, but not the
     * subtitles, is [zoom] times as large as fits.
     */
    @Composable
    fun Picture(modifier: Modifier, raised: Boolean, zoom: () -> Float)

    interface Listener {
        /** A picture is on screen, for the first time or after a change. */
        fun onPicture()
        fun onWaiting(waiting: Boolean)
        fun onPaused(paused: Boolean)
        fun onSeeked()
        fun onEnded()
        /** The video stopped, or goes on without its subtitles. */
        fun onStopped(trouble: Trouble)
    }
}
