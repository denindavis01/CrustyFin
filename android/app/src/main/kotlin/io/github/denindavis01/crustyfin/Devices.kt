package io.github.denindavis01.crustyfin

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.denindavis01.crustyfin.core.CrustyCoreInterface
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.PlaybackInterface
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemoteDevices
import io.github.denindavis01.crustyfin.core.RemotePlaying
import io.github.denindavis01.crustyfin.player.PlayOrder
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.delay

/** What is shown of a title. */
data class Shown(val title: String, val subtitle: String, val poster: String?)

val RemotePlaying.shown get() = Shown(title, subtitle, poster)

/** A title on its way to [to], from the device [from] or from here. */
class OnItsWay(val title: Shown, val to: RemoteDevice, val from: RemoteDevice?) {
    enum class End { PLAYS, CALLED_OFF, FAILED }

    internal val ended = CompletableDeferred<End>()
    val end: Deferred<End> get() = ended
}

private const val WITH_DEVICES = 20_000L
private const val WITHOUT = 60_000L
private const val NOT_SOONER = 10_000_000_000L

/** The account's other devices with CrustyFin open, which a phone controls. */
@Stable
class Devices(private val core: AppCore) {
    /** As last heard, by name. */
    var known by mutableStateOf(emptyList<RemoteDevice>())
        private set

    /** The device to show below every screen: one that plays before a paused one, and the same as long as it has its title. */
    var playing by mutableStateOf<RemoteDevice?>(null)
        private set

    /** Only one title moves at a time. */
    var onItsWay by mutableStateOf<OnItsWay?>(null)
        private set

    /** A device whose page should open once the player is gone. */
    var opening by mutableStateOf<RemoteDevice?>(null)

    /** Takes the phone's volume buttons while a device's page is open. */
    var volumeKeys: ((up: Boolean) -> Unit)? = null

    private var askedAt: Long? = null

    /** Goes up when [known] changes other than by [ask]. */
    private var changes = 0

    /** Asks again, unless that was done just now. */
    suspend fun askNowAndThen() {
        if (askedAt.let { it == null || System.nanoTime() - it > NOT_SOONER }) ask()
    }

    /** Which devices there are now, and whether they can play [item]. */
    suspend fun ask(item: ItemKey? = null): List<RemoteDevice> {
        askedAt = System.nanoTime()
        var found = known
        core.events.attempt {
            var answer: RemoteDevices
            do {
                // An answer on its way since before that would bring the old state back.
                val before = changes
                answer = core.ask { remoteDevices(item) }
            } while (changes != before)
            val silent = known.filter { old -> answer.incomplete && answer.devices.none { it.id == old.id } }
            found = answer.devices + silent
            // Another title may be fine.
            hear(found.map { it.copy(refusal = null) })
        }
        return found
    }

    /** Keeps asking while the app is on screen, so that a PC opened later shows up. */
    suspend fun watch() {
        while (true) {
            ask()
            delay(if (known.isEmpty()) WITHOUT else WITH_DEVICES)
        }
    }

    /** What the page of one device learned. */
    fun heard(id: String, playing: RemotePlaying?) {
        val old = known.find { it.id == id } ?: return
        if (old.playing?.item != playing?.item) changes++
        hear(known.map { if (it === old) it.copy(playing = playing) else it })
    }

    /** Another account has other devices. */
    fun forget() {
        if (onItsWay != null) callOff()
        changes++
        known = emptyList()
        playing = null
    }

    private fun hear(devices: List<RemoteDevice>) {
        for (old in known) {
            val item = old.playing?.takeUnless { it.isChannel }?.item ?: continue
            // The title's page and the first page show how far it got.
            if (devices.find { it.id == old.id }?.playing?.item != item) core.act { remoteEnded(item) }
        }
        known = devices
        val before = playing
        // One with another player open can't be controlled.
        val open = devices.filter { it.playing?.controllable == true }
        playing = open.find { it.id == before?.id && it.playing?.item == before.playing?.item }
            ?: open.find { it.playing?.paused == false } ?: open.firstOrNull()
    }

    fun play(order: PlayOrder, title: Shown, to: RemoteDevice) =
        send(OnItsWay(title, to, null)) { remotePlay(order.item, order.version, order.page, to.id) }

    fun move(title: Shown, from: RemoteDevice, to: RemoteDevice) = send(OnItsWay(title, to, from)) { remoteMove(from.id, to.id) }

    /** From the phone's own player, which stays paused until the title plays there. */
    fun handOver(playback: PlaybackInterface, at: Double, title: Shown, to: RemoteDevice) =
        send(OnItsWay(title, to, null)) { playback.handOver(to.id, at) }

    fun callOff() = core.act { callOffHandOver() }

    /** Goes on when the screen it was asked on is closed. */
    private fun send(way: OnItsWay, work: suspend CrustyCoreInterface.() -> Boolean): OnItsWay {
        onItsWay = way
        core.outlasting {
            var end = OnItsWay.End.FAILED
            core.events.attempt { end = if (core.ask(work)) OnItsWay.End.PLAYS else OnItsWay.End.CALLED_OFF }
            if (onItsWay === way) onItsWay = null
            way.ended.complete(end)
            // The old device has stopped, or is paused.
            ask()
        }
        return way
    }
}
