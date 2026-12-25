package io.github.denindavis01.crustyfin.ui

import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.OnItsWay
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemoteDevices
import io.github.denindavis01.crustyfin.core.RemotePlaying
import io.github.denindavis01.crustyfin.core.RemoteSession
import io.github.denindavis01.crustyfin.core.RemoteTracks
import io.github.denindavis01.crustyfin.shown
import io.github.denindavis01.crustyfin.trf
import kotlin.math.abs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** When to ask again after something was sent. What the second answer says is believed. */
private const val FIRST = 300L
private const val SECOND = 1_000L
private const val REGULAR = 2_000L

/** How long the device may take to answer. */
private const val PATIENCE = 4_000L

/** How long the next episode may take to turn up, perhaps on another server. */
private const val BETWEEN_EPISODES = 10_000L

private const val TICK = 250L
private const val VOLUME_EVERY = 150L

/** The server moves the position along in steps, so a small difference means nothing. */
private const val DRIFT = 1.5
private const val SKIP = 10.0

/** What a device is doing, as far as this page is concerned. */
enum class Doing { ASKING, PLAYS, BETWEEN_EPISODES, NOTHING, GONE }

private class Order(val device: String, val to: RemoteSession, val command: RemoteCommand) {
    /** The server took it, or never will. */
    val done = CompletableDeferred<Unit>()
}

/** Controls what one device plays, and follows the title when it moves to another. */
class RemoteModel(
    private val core: AppCore,
    id: String,
    name: String,
    private val now: () -> Long = SystemClock::elapsedRealtime,
) : ViewModel() {
    var id by mutableStateOf(id)
        private set
    var name by mutableStateOf(name)
        private set
    var doing by mutableStateOf(Doing.ASKING)
        private set

    /** The title to show, also while it is on its way and before the device has answered. */
    var title by mutableStateOf(core.devices.known.find { it.id == id }?.playing?.shown)
        private set

    /** What the device plays, already with what it was just told. */
    var playing by mutableStateOf<RemotePlaying?>(null)
        private set
    var position by mutableDoubleStateOf(0.0)
        private set
    var tracks by mutableStateOf<RemoteTracks?>(null)
        private set

    /** It was stopped from here, so there is nothing left to show. */
    var closed by mutableStateOf(false)
        private set

    /** Other devices play something too. */
    val others get() = core.devices.known.any { it.id != id && it.playing?.controllable == true }

    /** The title that is on its way here. */
    val onItsWay get() = core.devices.onItsWay?.takeIf { it.to.id == id }

    /** The device's own words. */
    private var heard: RemotePlaying? = null
    private var toldAt = -PATIENCE

    /** Since when a report is awaited, and the last one before. */
    private var awaited: Pair<Long, String>? = null
    private var stoppedAt: Long? = null
    private var quietSince: Long? = null
    private var countedAt = 0L
    private var volume: Int? = null
    private var volumeJob: Job? = null
    private val askSoon = Channel<Unit>(Channel.CONFLATED)
    private val outgoing = Channel<Order>(Channel.UNLIMITED)

    init {
        core.devices.onItsWay?.takeIf { it.to.id == id || it.from?.id == id }?.let(::follow)
        // One after the other, so that they arrive in order.
        viewModelScope.launch {
            for (order in outgoing) {
                try {
                    core.ask { remoteSend(order.to, order.command) }
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // The title may be on another device by now.
                    if (order.device == id) noAnswer()
                }
                order.done.complete(Unit)
            }
        }
    }

    private fun turnTo(id: String, name: String) {
        this.id = id
        this.name = name
        doing = Doing.ASKING
        title = null
        playing = null
        heard = null
        tracks = null
        awaited = null
        stoppedAt = null
        quietSince = null
        volume = null
        toldAt = -PATIENCE
    }

    /** Shows the device a title is going to. If it doesn't get there, the old one still has it. */
    private fun follow(way: OnItsWay) {
        turnTo(way.to.id, way.to.name)
        title = way.title
        viewModelScope.launch {
            val end = way.end.await()
            val from = way.from
            when {
                end == OnItsWay.End.PLAYS -> {}
                from != null -> {
                    turnTo(from.id, from.name)
                    title = way.title
                }
                end == OnItsWay.End.CALLED_OFF -> closed = true
            }
            askSoon.trySend(Unit)
        }
    }

    fun moveTo(device: RemoteDevice) {
        val title = playing?.shown ?: return
        follow(core.devices.move(title, RemoteDevice(id, name, playing, null), device))
    }

    fun callOff() = core.devices.callOff()

    /** Follows the device for as long as the page is on screen. */
    suspend fun watch() = coroutineScope {
        launch {
            countedAt = now()
            while (true) {
                delay(TICK)
                count()
            }
        }
        launch { snapshotFlow { onItsWay }.collect { askSoon.trySend(Unit) } }
        while (true) {
            if (onItsWay == null) ask()
            giveUp()
            // While one step follows another, it asks only after the last.
            do {
                val woken = withTimeoutOrNull(untilNext()) { askSoon.receive() } != null
            } while (woken && now() - toldAt < FIRST)
        }
    }

    private fun untilNext(): Long {
        val since = now() - toldAt
        val regular = when {
            since < FIRST -> FIRST - since
            since < SECOND -> SECOND - since
            doing == Doing.BETWEEN_EPISODES -> SECOND
            else -> REGULAR
        }
        val limit = listOfNotNull(awaited?.first, stoppedAt).minOfOrNull { it + PATIENCE - now() }
        return minOf(regular, limit ?: regular).coerceAtLeast(1)
    }

    /** The position moves along by itself between two answers. */
    private fun count() {
        val time = now()
        val playing = playing
        if (doing == Doing.PLAYS && playing != null && !playing.paused) {
            val end = playing.durationSecs.takeIf { it > 0 } ?: Double.MAX_VALUE
            position = (position + (time - countedAt) / 1000.0).coerceAtMost(maxOf(end, position))
        }
        countedAt = time
    }

    private suspend fun ask() {
        val (device, askedAt, toldBefore) = Triple(id, now(), toldAt)
        // Between two episodes the next one may come from another server.
        val server = heard?.session?.serverId.takeIf { quietSince == null }
        val answer = try {
            core.ask { remoteDevice(device, server) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            return
        }
        // It says nothing about what was sent after the question.
        if (device == id && toldBefore == toldAt && onItsWay == null) take(answer, askedAt, everywhere = server == null)
    }

    private fun take(answer: RemoteDevices, askedAt: Long, everywhere: Boolean) {
        val device = answer.devices.firstOrNull()
        val new = device?.playing
        if (new == null) {
            // A server that didn't answer may know more.
            if (device != null || !answer.incomplete) nothingPlays(isThere = device != null, everywhere)
            return
        }
        core.devices.heard(id, new)
        quietSince = null
        if (awaited?.second != new.reported) awaited = null
        val before = playing
        val same = before != null && before.item == new.item && before.session == new.session
        heard = new
        // The device may not have come to it yet.
        if (same && doing == Doing.PLAYS && askedAt - toldAt < SECOND) return
        show(new)
        if (!same || before.version != new.version) {
            // A title that begins isn't the one that was to stop.
            if (!same) stoppedAt = null
            loadTracks(new)
        }
    }

    private fun show(new: RemotePlaying) {
        doing = Doing.PLAYS
        if (new.item != playing?.item || new.paused || abs(new.positionSecs - position) > DRIFT) position = new.positionSecs
        playing = new
        title = new.shown
    }

    private fun nothingPlays(isThere: Boolean, everywhere: Boolean) {
        if (stoppedAt != null) {
            core.devices.heard(id, null)
            closed = true
            return
        }
        val since = quietSince ?: now().also { quietSince = it }
        if (!everywhere) {
            askSoon.trySend(Unit)
            return
        }
        val recent = now() - since < BETWEEN_EPISODES
        // One that lost its connection is back in a moment.
        if (recent && !isThere && doing == Doing.PLAYS) return
        core.devices.heard(id, null)
        awaited = null
        val episodeMayCome = recent && heard?.isEpisode == true
        doing = if (episodeMayCome) Doing.BETWEEN_EPISODES else if (isThere) Doing.NOTHING else Doing.GONE
    }

    private fun loadTracks(of: RemotePlaying) {
        tracks = null
        viewModelScope.launch {
            // Without them there is no button for them.
            val found = try {
                core.ask { remoteTracks(of.item, of.version) }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                return@launch
            }
            if (heard?.item == of.item && heard?.version == of.version) tracks = found
        }
    }

    private fun giveUp() {
        val since = listOfNotNull(awaited?.first, stoppedAt).minOrNull() ?: return
        if (now() - since >= PATIENCE) noAnswer()
    }

    /** Back to what the device last said. */
    private fun noAnswer() {
        awaited = null
        stoppedAt = null
        heard?.let { if (doing == Doing.PLAYS) show(it) }
        core.events.say(trf("{} didn't respond", name), isError = true)
    }

    /** Sends [command], and shows at once what it will [change]. */
    private fun tell(command: RemoteCommand, change: RemotePlaying.() -> RemotePlaying = { this }): Order? {
        // A finger may still be on a button when the title ends.
        val before = playing?.takeIf { doing == Doing.PLAYS } ?: return null
        playing = before.change()
        toldAt = now()
        if (command == RemoteCommand.Stop) {
            stoppedAt = toldAt
        } else {
            awaited = toldAt to (awaited?.second ?: heard?.reported.orEmpty())
        }
        val order = Order(id, before.session, command)
        outgoing.trySend(order)
        askSoon.trySend(Unit)
        return order
    }

    fun togglePause() {
        val paused = playing?.paused ?: return
        tell(if (paused) RemoteCommand.Resume else RemoteCommand.Pause) { copy(paused = !paused) }
    }

    fun skip(forward: Boolean) {
        val end = playing?.durationSecs?.takeIf { it > 0 } ?: Double.MAX_VALUE
        position = (position + if (forward) SKIP else -SKIP).coerceIn(0.0, end)
        tell(if (forward) RemoteCommand.SkipForward else RemoteCommand.SkipBack)
    }

    fun seekTo(secs: Double) {
        position = secs
        tell(RemoteCommand.SeekTo(secs))
    }

    fun next() {
        tell(RemoteCommand.Next)
    }

    fun stop() {
        tell(RemoteCommand.Stop)
    }

    fun toggleFullscreen() {
        tell(RemoteCommand.ToggleFullscreen)
    }

    fun pickSound(index: Int) {
        tell(RemoteCommand.Audio(index)) { copy(audio = index) }
    }

    fun pickSubtitles(index: Int?) {
        tell(RemoteCommand.Subtitles(index)) { copy(subtitles = index ?: -1) }
    }

    fun toggleMute() {
        val muted = playing?.muted ?: return
        tell(RemoteCommand.Mute(!muted)) { copy(muted = !muted) }
    }

    /** Shows it at once and sends it now and then, the last one always. */
    fun setVolume(percent: Int) {
        val before = playing?.takeIf { doing == Doing.PLAYS } ?: return
        val wanted = percent.coerceIn(0, 100)
        if (wanted == before.volume) return
        playing = before.copy(volume = wanted)
        volume = wanted
        if (volumeJob?.isActive == true) return
        volumeJob = viewModelScope.launch {
            while (true) {
                val next = volume ?: break
                volume = null
                // On a slow connection they would pile up.
                tell(RemoteCommand.Volume(next.toDouble()))?.done?.await()
                delay(VOLUME_EVERY)
            }
        }
    }

    fun volumeBy(step: Int) {
        playing?.volume?.let { setVolume(it + step) }
    }
}
