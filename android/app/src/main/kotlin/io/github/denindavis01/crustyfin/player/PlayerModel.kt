package io.github.denindavis01.crustyfin.player

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.OnItsWay
import io.github.denindavis01.crustyfin.Shown
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.NowPlaying
import io.github.denindavis01.crustyfin.core.PlayChange
import io.github.denindavis01.crustyfin.core.PlayChapter
import io.github.denindavis01.crustyfin.core.PlayCue
import io.github.denindavis01.crustyfin.core.PlayStream
import io.github.denindavis01.crustyfin.core.PlayTrack
import io.github.denindavis01.crustyfin.core.PlaybackInterface
import io.github.denindavis01.crustyfin.core.PlayerSettings
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemoteOrder
import io.github.denindavis01.crustyfin.core.SeekPicture
import io.github.denindavis01.crustyfin.core.SkipOffer
import io.github.denindavis01.crustyfin.core.VersionKey
import io.github.denindavis01.crustyfin.forPeople
import io.github.denindavis01.crustyfin.tr
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * What was chosen to play. [page] is the generation of the details page it was chosen on. [takenFrom] is the device
 * that plays it now, and this goes on where that one is. [sent] is what a remote asked for, with where to begin.
 */
class PlayOrder(
    val item: ItemKey,
    val version: VersionKey? = null,
    val page: ULong? = null,
    val fromStart: Boolean = false,
    val takenFrom: String? = null,
    val sent: RemoteOrder? = null,
)

/** Why nothing plays, and what to do again if that may help. */
class Problem(val text: String, val again: (() -> Unit)?)

private const val TICK = 250L
private const val REPORT_TICKS = 40
private const val LAND = 500L

/** By then the player shows what a remote changed, if anything did. */
private const val ANSWER = 300L

/** Seeking stops this long before the end, so holding the button doesn't finish the video. */
private const val END_MARGIN = 5_000L
private const val WELL_INTO = 3_000L

/** Lengths differ by a little. A stream in a lower quality that ends longer before the end broke off. */
private const val EARLY = 10_000L

/** A stream in a lower quality that loads nothing for so many ticks won't go on. */
private const val STUCK_TICKS = 120

/** Until those the viewer chose are read. */
private val UsualSettings = PlayerSettings(
    swipeLevels = true, swipeSeek = true, pinchZoom = true, holdChapters = true, rememberBrightness = false, brightness = null,
    startFilled = false, backSecs = 10u, forwardSecs = 10u, chapterMarks = true, skipOffer = SkipOffer.ALL, skipOfferSecs = 10u,
    skipCredits = false, seekPictures = true, swipePictures = true,
)

private fun Long.secs() = this / 1000.0
private fun Double.millis() = (this * 1000).toLong()

/**
 * Plays one title and what follows it. Tells the core what happens, which reports it to the server.
 * It lasts as long as the player's activity, also through rotations.
 */
@Stable
class PlayerModel(
    private val core: AppCore,
    private val engine: VideoEngine,
    private val order: PlayOrder,
    private val device: () -> DeviceCaps,
    private val scope: CoroutineScope = MainScope(),
    /** Only where a remote can change it. */
    private val loudness: Loudness? = null,
) : VideoEngine.Listener {
    /** Nothing until the server has answered. */
    var playing by mutableStateOf<NowPlaying?>(null)
        private set
    var stream by mutableStateOf<PlayStream?>(null)
        private set
    var next by mutableStateOf<Card?>(null)
        private set
    var chapters by mutableStateOf(emptyList<PlayChapter>())
        private set

    /** What comes with the video was loaded: the next episode, the chapters and the pictures for seeking. */
    var complete by mutableStateOf(false)
        private set
    var paused by mutableStateOf(false)
        private set

    /** The video is loading. */
    var waiting by mutableStateOf(true)
        private set
    var position by mutableLongStateOf(0)
        private set
    var duration by mutableLongStateOf(0)
        private set
    var buffered by mutableLongStateOf(0)
        private set

    /** Where a seek will go when the viewer is done choosing. */
    var aim by mutableStateOf<Long?>(null)
        private set
    var cue by mutableStateOf<PlayCue?>(null)
        private set
    var problem by mutableStateOf<Problem?>(null)
        private set
    var closed by mutableStateOf(false)
        private set

    /** The title is on its way to another device. Until it plays there it stays paused here. */
    var leaving by mutableStateOf<OnItsWay?>(null)
        private set

    private var playback: PlaybackInterface? = null

    /** The first picture was on screen, so the server knows of it. */
    var seen by mutableStateOf(false)
        private set
    private var ended = false
    private var ticks = 0

    /** How long the video has been loading nothing, and what was loaded then. */
    private var stuck = 0
    private var loaded = 0L
    private var landing: Job? = null
    private var passing = false

    /** One change of stream at a time. */
    private val turns = Mutex()

    /** The next episode is being asked for. */
    private var moving = false

    /** The viewer did something else meanwhile. */
    private var calledOff = false

    /** How often a remote paused it. Those who are watching should see that it isn't stuck. */
    var pausedFromAfar by mutableIntStateOf(0)
        private set

    /** How many reports there were. */
    private var reports = 0

    /** The volume and whether it is muted, as the server knows it. */
    private var toldSound: Pair<Int, Boolean>? = null

    /** The app isn't on screen. Then nothing plays, and the system may take the decoder away. */
    private var away = false
    private var playedBefore = false
    private var broken = false

    private class Ready(val playback: PlaybackInterface) {
        val playing = playback.now()
        val stream = playback.stream()
    }

    init {
        engine.listener = this
        engine.play()
        begin()
        scope.launch {
            while (true) {
                delay(TICK)
                tick()
            }
        }
    }

    val shape get() = engine.shape

    /** How the viewer wants the player to behave. They are there before the video is. */
    var settings by mutableStateOf(UsualSettings)
        private set

    /** One step back, for -1, or ahead, in milliseconds. */
    fun stepTo(side: Int) = if (side < 0) -settings.backSecs.toLong() * 1_000 else settings.forwardSecs.toLong() * 1_000

    fun keepBrightness(level: Float) {
        if (settings.rememberBrightness) core.act { keepBrightness(level) }
    }

    /** Where the title comes from. */
    val serverId get() = (playing?.item ?: order.item).serverId

    /** A picture is on screen and moves. */
    val playsNow get() = seen && !paused && problem == null && !closed

    @Composable
    fun Picture(modifier: Modifier, raised: Boolean, zoom: () -> Float) = engine.Picture(modifier, raised, zoom)

    private suspend inline fun trying(work: () -> Unit, failed: (String) -> Unit) = try {
        work()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        failed(e.forPeople())
    }

    private fun begin() {
        problem = null
        waiting = true
        scope.launch {
            trying({
                settings = core.ask { playerSettings() }
                val ready = core.ask {
                    val playback = when {
                        order.sent != null -> playSent(order.sent, device())
                        order.takenFrom != null -> remoteTake(order.takenFrom, device())
                        else -> play(order.item, order.version, order.page, order.fromStart, device())
                    }
                    playback?.let(::Ready)
                }
                // Something else was sent to a device meanwhile, or this TV can't be controlled any more.
                if (ready == null) return@trying close()
                order.takenFrom?.let { core.devices.heard(it, null) }
                show(ready)
            }) { problem = Problem(it, ::begin) }
        }
    }

    private fun show(ready: Ready) {
        playback = ready.playback
        playing = ready.playing
        seen = false
        complete = false
        next = null
        chapters = emptyList()
        cue = null
        aim = null
        duration = ready.playing.durationSecs.millis()
        toldSound = null
        tellSound()
        if (ready.playing.withoutAudioFile) {
            val why = if (ready.playing.downloaded) {
                tr("The chosen sound track is a separate file that isn't downloaded, so another one plays")
            } else {
                tr("The chosen sound track is a separate file the server won't stream to your account, so another one plays")
            }
            core.events.say(why, isError = true)
        }
        if (ready.playing.withoutSubtitle) {
            val why = if (ready.playing.downloaded) {
                tr("This device can't show these subtitles without the server")
            } else {
                tr("This device can't show these subtitles, and the server can't draw them")
            }
            core.events.say(why, isError = true)
        }
        open(ready.stream, ready.playing.startSecs.millis())
        sayNews(ready.playback)
        complete(ready.playback)
    }

    /** Says why the original plays although a lower quality was chosen. */
    private fun sayNews(playback: PlaybackInterface) {
        playback.takeNews()?.let { core.events.say(it, isError = true) }
    }

    /** Loads what comes with the video. It is asked for at once, so that an intro at the very start is known in time. */
    private fun complete(playback: PlaybackInterface) {
        load(playback, { loadChapters() }) { chapters = playback.chapters() }
        load(playback, { loadExtras() }) {
            next = playback.nextEpisode()
            complete = true
        }
    }

    private fun load(playback: PlaybackInterface, what: suspend PlaybackInterface.() -> Unit, then: () -> Unit) = scope.launch {
        // The video plays without these.
        trying({
            core.ask { playback.what() }
            if (playback === this@PlayerModel.playback) then()
        }) {}
    }

    private fun open(stream: PlayStream, from: Long) {
        this.stream = stream
        waiting = true
        ended = false
        stuck = 0
        position = from
        engine.open(playing!!, stream, from)
    }

    private fun tick() {
        val playback = playback ?: return
        if (away || problem != null) return
        position = engine.position
        buffered = engine.buffered
        // What is watched is judged by the length, and a converted stream may stop short.
        engine.duration.let { if (it > 0) duration = if (stream?.limit == null) it else maxOf(it, runtime) }
        if (isStuck()) return giveUpQuality()
        if (!seen || ended) return
        tellSound()
        if (++ticks % REPORT_TICKS == 0) report(PlayChange.TIME)
        // Also while paused, when a seek can lead somewhere else.
        val now = playback.moment(position.secs(), duration.secs(), mayMove = !paused && aim == null)
        cue = now.cue
        now.seekTo?.let(::pass)
        if (now.playNext) playNext(byItself = true)
    }

    /** The server converts this video for the quality chosen, and has stopped sending it. */
    private fun isStuck(): Boolean {
        val loads = !waiting || paused || buffered != loaded || stream?.limit == null
        loaded = buffered
        stuck = if (loads) 0 else stuck + 1
        return stuck == STUCK_TICKS
    }

    /** Goes on with the original, after a lower quality broke off. */
    private fun giveUpQuality() {
        val (meant, broke, at) = Triple(playback, stream, engine.position)
        waiting = true
        scope.launch {
            turns.withLock {
                // Meanwhile something else may have been chosen, or the next episode has come.
                val playback = playback?.takeIf { it === meant && stream === broke } ?: return@withLock
                trying({
                    val original = core.ask { giveUp(playback, at) }
                    if (original == null) return@trying offerRetry()
                    open(original, at)
                    sayNews(playback)
                }) { offerRetry(::giveUpQuality) }
            }
        }
    }

    private suspend fun giveUp(playback: PlaybackInterface, at: Long) = playback.giveUpLimit(at.secs())

    private fun report(change: PlayChange, paused: Boolean = this.paused) {
        if (!seen || ended || problem != null) return
        reports++
        playback?.progress(engine.position.secs(), paused, change)
    }

    /** The server forgot what plays here. */
    fun tellAgain() = report(PlayChange.TIME)

    private fun tellSound() {
        val now = loudness?.run { percent to muted } ?: return
        if (now == toldSound) return
        toldSound = now
        playback?.sound(now.first.toDouble(), now.second)
        report(PlayChange.TIME)
    }

    override fun onPicture() {
        waiting = false
        if (seen) return
        val playback = playback ?: return
        seen = true
        playback.started(engine.position.secs(), paused)
    }

    override fun onWaiting(waiting: Boolean) {
        if (problem == null) this.waiting = waiting
    }

    override fun onPaused(paused: Boolean) {
        this.paused = paused
        report(if (paused) PlayChange.PAUSED else PlayChange.RESUMED)
    }

    override fun onSeeked() {
        position = engine.position
        ended = false
        if (!passing) {
            calledOff = true
            playback?.wentTo(position.secs())
        }
        report(PlayChange.TIME)
    }

    override fun onEnded() {
        val playback = playback ?: return
        // A step back in the last second still counts.
        if (aim != null) return land()
        if (stream?.limit != null && endsEarly()) return giveUpQuality()
        ended = true
        if (playback.goesOn()) return playNext(byItself = true)
        playback.missingNext()?.let { core.events.say(it, isError = true) }
        close()
    }

    /** How long the played version is, as the server knows it. */
    private val runtime get() = playing?.durationSecs?.millis() ?: 0

    /** A stream that ends well before the played version does broke off. */
    private fun endsEarly(): Boolean {
        val whole = if (runtime > 0) runtime else engine.duration
        return engine.position < whole - minOf(EARLY, whole / 10)
    }

    override fun onStopped(trouble: Trouble) {
        val playback = playback ?: return
        when {
            away -> broken = true
            trouble == Trouble.CONNECTION -> if (stream?.limit == null) offerRetry() else giveUpQuality()
            trouble == Trouble.SUBTITLES -> scope.launch {
                core.events.say(tr("The subtitles didn't load"), isError = true)
                pickSubtitle(null).join()
                // Meanwhile the next episode may have come, which has no trouble.
                if (playback !== this@PlayerModel.playback) return@launch
                if (stream?.subtitle == null) engine.retry() else offerRetry()
            }
            else -> scope.launch {
                waiting = true
                turns.withLock {
                    if (playback !== this@PlayerModel.playback) return@withLock
                    val at = engine.position
                    trying({
                        val other = core.ask { playback.convert(at.secs()) }
                        if (other == null) fail(tr("This device can't play this video")) else open(other, at)
                        sayNews(playback)
                    }, ::fail)
                }
            }
        }
    }

    private fun offerRetry(again: () -> Unit = engine::retry) {
        // Otherwise the server, and a remote with it, takes it to play on.
        report(PlayChange.PAUSED, paused = true)
        val why = if (stream?.local == true) tr("The downloaded file can't be read") else tr("The server stopped sending the video")
        problem = Problem(why) {
            problem = null
            report(PlayChange.TIME)
            waiting = true
            again()
        }
    }

    private fun fail(text: String) {
        end(failed = true)
        problem = Problem(text, null)
    }

    /** Tells the server that this title is over, even when the player is closed meanwhile. */
    private fun end(failed: Boolean = false) {
        val playback = playback ?: return
        this.playback = null
        val (at, of, watched) = Triple(engine.position.secs(), duration.secs(), ended)
        core.act { playback.stop(at, of, watched, failed) }
    }

    fun togglePause() {
        if (leaving != null) return
        if (paused) engine.play() else engine.pause()
    }

    fun goTo(secs: Double) {
        // Otherwise a step just before would still land.
        forgetAim()
        engine.seekTo(secs.millis())
    }

    /** Goes past a part. Unlike another seek, this doesn't choose what follows. */
    fun pass(secs: Double) {
        passing = true
        goTo(secs)
        passing = false
    }

    /** Moves where a seek will go, and returns how far. It goes there after a moment without another step. */
    fun aimBy(step: Long): Long {
        val from = aim ?: engine.position
        aimAt(from + step)
        landing = scope.launch {
            delay(LAND)
            land()
        }
        return (aim ?: from) - from
    }

    fun aimAt(target: Long) {
        landing?.cancel()
        // Without a length every target would be the start.
        if (seen && duration > 0 && leaving == null) aim = target.coerceIn(0, maxOf(duration - END_MARGIN, minOf(engine.position, duration), 0))
    }

    fun land() {
        landing?.cancel()
        aim?.let(engine::seekTo)
        aim = null
    }

    /** Doesn't seek after all. */
    fun forgetAim() {
        landing?.cancel()
        aim = null
    }

    fun chapterAt(position: Long): PlayChapter? = chapters.lastOrNull { it.startSecs.millis() <= position }

    /** Goes to the chapter before or after this one, and returns it if there is one. Well into this one, before is its start. */
    fun toChapter(side: Int): PlayChapter? {
        if (!seen || leaving != null) return null
        val at = engine.position
        val chapter = if (side > 0) {
            chapters.firstOrNull { it.startSecs.millis() > at }
        } else {
            chapters.lastOrNull { it.startSecs.millis() < at - WELL_INTO }
        }
        return chapter?.also { goTo(it.startSecs) }
    }

    /** What the video shows at [position], if the server has pictures of it and they are wanted. */
    fun pictureAt(position: Long): SeekPicture? = if (settings.seekPictures) playback?.pictureAt(position.secs()) else null

    /** Changes the sound. The subtitles stay as they are by the time it happens. */
    fun pickSound(track: Int) = change { playback, now, at -> playback.pick(track, now.subtitle, now.drawn, at) }

    /** Changes the subtitles, or turns them off. [drawn]: the server draws them into the picture. */
    fun pickSubtitle(track: Int?, drawn: Boolean = false) = change { playback, now, at -> playback.pick(now.audio, track, drawn, at) }

    /** Goes on in another quality, where null is the original. Until the server sends it, this one plays on. */
    fun pickQuality(limit: UInt?) = change { playback, _, at -> playback.setQuality(limit, at) }

    /** Changes a track or the quality, which takes another stream when the player can't do it by itself. */
    private fun change(pick: suspend (PlaybackInterface, PlayStream, Double) -> PlayStream): Job {
        val meant = playback
        return scope.launch {
            turns.withLock {
                // Meanwhile the next episode may have come, which has other tracks.
                val playback = playback?.takeIf { it === meant } ?: return@withLock
                core.events.attempt {
                    val (now, at) = (stream ?: return@attempt) to engine.position.secs()
                    val after = core.ask { pick(playback, now, at) }
                    if (playback !== this@PlayerModel.playback) return@attempt
                    if (after.url == stream?.url) {
                        stream = after
                        engine.choose(after)
                    } else {
                        open(after, engine.position)
                    }
                    sayNews(playback)
                    report(PlayChange.TIME)
                }
            }
        }
    }

    /** [byItself]: nobody asked for it, so until it is there it can be called off. */
    fun playNext(byItself: Boolean = false) {
        if (moving || leaving != null) return
        moving = true
        calledOff = false
        scope.launch {
            turns.withLock {
                val before = playback ?: return@withLock
                trying({
                    val ready = core.ask { Ready(before.playNext()) }
                    if (byItself && calledOff) {
                        core.act { ready.playback.stop(0.0, 0.0, false, false) }
                        if (ended) close()
                    } else {
                        end()
                        show(ready)
                    }
                }) {
                    core.events.say(it, isError = true)
                    // Without it, the end of this one asks again, and then closes the player.
                    stay()
                    if (ended) close()
                }
            }
            moving = false
        }
    }

    /** Does what a remote asks. It takes the next report as the answer, so there is one even when nothing changed. */
    fun obey(command: RemoteCommand) {
        val before = reports
        var work: Job? = null
        when (command) {
            RemoteCommand.Stop -> return close()
            RemoteCommand.Resume -> if (paused) togglePause()
            RemoteCommand.Pause -> if (!paused) pauseFromAfar()
            RemoteCommand.PlayPause -> if (paused) togglePause() else pauseFromAfar()
            RemoteCommand.Next -> if (next != null) playNext()
            RemoteCommand.Previous -> jump(0)
            RemoteCommand.SkipBack -> jump(engine.position + stepTo(-1))
            RemoteCommand.SkipForward -> jump(engine.position + stepTo(1))
            is RemoteCommand.SeekTo -> jump(command.secs.millis())
            is RemoteCommand.Volume -> loudness?.set(command.percent)
            is RemoteCommand.VolumeBy -> loudness?.run { set(percent + command.percent) }
            is RemoteCommand.Mute -> loudness?.run { muted = command.on ?: !muted }
            is RemoteCommand.Audio -> if (playing.has(command.index) { audio }) work = pickSound(command.index)
            is RemoteCommand.Subtitles -> {
                val track = command.index
                if (track == null || playing.has(track) { subtitles }) work = pickSubtitle(track)
            }
            RemoteCommand.ToggleFullscreen -> {}
        }
        tellSound()
        scope.launch {
            work?.join() ?: delay(ANSWER)
            if (reports == before) report(PlayChange.TIME)
        }
    }

    private fun pauseFromAfar() {
        togglePause()
        pausedFromAfar++
    }

    private fun NowPlaying?.has(track: Int, among: NowPlaying.() -> List<PlayTrack>) = this != null && among().any { it.index == track }

    /** Like a seek of the viewer, it stops before the end. */
    private fun jump(to: Long) {
        aimAt(to)
        land()
    }

    /** Goes on with the title on another device, and closes the player once it plays there. */
    fun handOver(to: RemoteDevice) {
        val meant = playback
        scope.launch {
            turns.withLock {
                // Meanwhile the next episode may have come.
                val (playback, playing) = (playback?.takeIf { it === meant } ?: return@withLock) to (playing ?: return@withLock)
                forgetAim()
                engine.pause()
                val way = core.devices.handOver(playback, engine.position.secs(), Shown(playing.title, playing.subtitle, null), to)
                leaving = way
                val plays = way.end.await() == OnItsWay.End.PLAYS
                leaving = null
                if (plays) {
                    core.devices.opening = to
                    close()
                }
            }
        }
    }

    /** Doesn't go on to the next episode. */
    fun stay() {
        calledOff = true
        playback?.stay()
        cue = null
    }

    fun onBackground() {
        if (away) return
        playedBefore = !paused
        // Paused first: that is the last the server hears if the app never comes back.
        engine.pause()
        away = true
    }

    fun onForeground() {
        if (!away) return
        away = false
        if (broken) {
            broken = false
            waiting = true
            engine.retry()
        }
        if (playedBefore) engine.play()
    }

    fun close() {
        if (closed) return
        closed = true
        if (leaving != null) core.devices.callOff()
        end()
        scope.cancel()
        engine.release()
    }
}
