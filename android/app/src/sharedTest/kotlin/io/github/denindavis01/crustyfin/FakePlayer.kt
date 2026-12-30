package io.github.denindavis01.crustyfin

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.NoHandle
import io.github.denindavis01.crustyfin.core.NowPlaying
import io.github.denindavis01.crustyfin.core.PlayChange
import io.github.denindavis01.crustyfin.core.PlayChapter
import io.github.denindavis01.crustyfin.core.PlayCue
import io.github.denindavis01.crustyfin.core.PlayMoment
import io.github.denindavis01.crustyfin.core.PlayQuality
import io.github.denindavis01.crustyfin.core.PlayStream
import io.github.denindavis01.crustyfin.core.PlayTrack
import io.github.denindavis01.crustyfin.core.Playback
import io.github.denindavis01.crustyfin.core.SeekPicture
import io.github.denindavis01.crustyfin.core.SubtitleLook
import io.github.denindavis01.crustyfin.core.SubtitleSource
import io.github.denindavis01.crustyfin.core.SubtitleWay
import io.github.denindavis01.crustyfin.player.Loudness
import io.github.denindavis01.crustyfin.player.VideoEngine
import kotlinx.coroutines.CompletableDeferred

/** One title of 100 seconds with two sound tracks and two subtitles. Notes what the server would be told. */
open class FakePlayback(val name: String = "a", private val start: Double = 0.0) : Playback(NoHandle) {
    val told = mutableListOf<String>()
    var now = PlayMoment(null, null, false)
    var after: FakePlayback? = null
    var goesOn = false
    var missing: String? = null
    var downloaded = false
    var converted = false
    var extras = false
    protected var picked = PlayStream(
        "$name/file", false, null, 1, null, false,
        listOf(SubtitleSource(3, SubtitleWay.InFile), SubtitleSource(4, SubtitleWay.Separate("$name/4.srt", "text/srt"))),
    )

    private fun Double.at() = "%.0f".format(this)

    /** Whether it plays on the device it was handed over to. */
    var arrival = CompletableDeferred<Boolean>()

    override suspend fun handOver(deviceId: String, positionSecs: Double): Boolean {
        told += "to $deviceId at ${positionSecs.at()}"
        return arrival.await()
    }

    override fun now() = NowPlaying(
        key(name), "Title $name", "2020", start, 100.0,
        listOf(PlayTrack(1, "English", "Dolby Digital • 5.1", "eng", 0u), PlayTrack(2, "Dutch", "", "nld", 1u)),
        listOf(PlayTrack(3, "English text", "", "eng", 0u), PlayTrack(4, "Dutch text", "", "nld", null)),
        listOf(PlayQuality(null, "Original"), PlayQuality(5_000_000u, "5 Mbit/s")),
        onlyOriginal = false,
        SubtitleLook(1f, 0xFFFFFFFFu, 0u, false, true),
        withoutSubtitle = false,
        withoutAudioFile = false,
        downloaded = downloaded,
    )

    override fun stream() = picked

    override suspend fun pick(audio: Int?, subtitle: Int?, drawn: Boolean, positionSecs: Double): PlayStream {
        told += "pick $audio $subtitle"
        picked = picked.copy(audio = audio, subtitle = subtitle, drawn = drawn, url = if (drawn) "$name/drawn" else "$name/file")
        return picked
    }

    override suspend fun convert(positionSecs: Double): PlayStream? {
        told += "convert ${positionSecs.at()}"
        if (converted) return null
        converted = true
        picked = picked.copy(url = "$name/converted", converted = true)
        return picked
    }

    override suspend fun setQuality(limit: UInt?, positionSecs: Double): PlayStream {
        told += "quality $limit"
        picked = picked.copy(url = if (limit == null) "$name/file" else "$name/$limit", converted = limit != null, limit = limit)
        return picked
    }

    override suspend fun giveUpLimit(positionSecs: Double): PlayStream? {
        if (picked.limit == null) return null
        told += "give up"
        news = "The original plays"
        picked = picked.copy(url = "$name/file", converted = false, limit = null)
        return picked
    }

    private var news: String? = null
    override fun takeNews() = news.also { news = null }

    override fun started(positionSecs: Double, paused: Boolean) {
        told += "started ${positionSecs.at()}"
    }

    override fun progress(positionSecs: Double, paused: Boolean, change: PlayChange) {
        told += "$change ${positionSecs.at()}".lowercase()
    }

    override suspend fun stop(positionSecs: Double, durationSecs: Double, ended: Boolean, failed: Boolean) {
        told += "stop ${positionSecs.at()} of ${durationSecs.at()}" + (if (ended) " ended" else "") + (if (failed) " failed" else "")
    }

    override fun sound(volume: Double?, muted: Boolean) {
        told += "sound ${volume?.at()}" + if (muted) " muted" else ""
    }

    override suspend fun loadChapters() = Unit

    override suspend fun loadExtras() {
        extras = true
    }

    override fun pictureAt(positionSecs: Double): SeekPicture? = null

    var parts = emptyList<PlayChapter>()
    override fun chapters() = parts

    override fun nextEpisode(): Card? = after?.let { card(it.name) }

    override suspend fun playNext(): Playback = after ?: throw failure("There is no next episode")

    var mayMove = true
    override fun moment(positionSecs: Double, durationSecs: Double, mayMove: Boolean): PlayMoment {
        this.mayMove = mayMove
        return now
    }

    /** Where the viewer went. */
    val went = mutableListOf<Double>()
    override fun wentTo(positionSecs: Double) {
        went += positionSecs
    }

    override fun stay() {
        told += "stay"
        if (now.cue is PlayCue.UpNext) now = PlayMoment(null, null, false)
        goesOn = false
    }

    override fun goesOn() = goesOn

    override fun missingNext() = missing
}

class FakeLoudness : Loudness {
    override var percent = 40
    override var muted = false
    override fun set(percent: Double) {
        this.percent = percent.toInt()
    }
}

/** Plays nothing, but says it does what it is told. */
class FakeEngine : VideoEngine {
    override var listener: VideoEngine.Listener? = null
    override var position = 0L
    override var duration = 0L
    override var buffered = 0L
    override val shape = 16f / 9f
    val told = mutableListOf<String>()
    var playing = false
    var stream: PlayStream? = null

    override fun open(playing: NowPlaying, stream: PlayStream, from: Long) {
        told += "open ${stream.url} $from"
        this.stream = stream
        position = from
    }

    /** What the player does once a video is loaded. */
    fun loaded() {
        duration = 100_000
        listener?.onWaiting(false)
        listener?.onPicture()
    }

    override fun choose(stream: PlayStream) {
        told += "choose ${stream.audio} ${stream.subtitle}"
        this.stream = stream
    }

    override fun play() = set(true)
    override fun pause() = set(false)

    private fun set(playing: Boolean) {
        if (this.playing == playing) return
        this.playing = playing
        listener?.onPaused(!playing)
    }

    override fun seekTo(position: Long) {
        told += "seek $position"
        this.position = position
        listener?.onSeeked()
    }

    override fun retry() {
        told += "retry"
    }

    override fun release() {
        told += "release"
        listener = null
    }

    @Composable
    override fun Picture(modifier: Modifier, raised: Boolean, zoom: () -> Float) {
        larger = zoom()
        Box(modifier)
    }

    /** How many times as large as it fits the picture was last. */
    var larger = 0f
}
