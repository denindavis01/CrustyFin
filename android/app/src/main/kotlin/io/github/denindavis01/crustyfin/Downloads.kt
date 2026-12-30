package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadProblem
import io.github.denindavis01.crustyfin.core.DownloadState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.time.Duration.Companion.minutes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The network in use. */
enum class Net { NONE, METERED, FREE }

/** The system lets the app work while it isn't on screen, on networks that cost by the byte too or not. */
data class Permit(val metered: Boolean)

/** Gets the system to let the app work while downloads run. */
interface Keeper {
    /** What the system allows now. It takes it back when it wants to. */
    val permit: StateFlow<Permit?>

    /** Asks for a permit, or for another one. Only heard while the app is on screen. [bytes]: what is left to fetch, if known. */
    fun ask(metered: Boolean, bytes: Long?)

    /** Nothing has moved for long. The system may try again later by itself. */
    fun rest()

    /** There is nothing to do any more. */
    fun callOff()
}

/** For tests of other things. */
object NoKeeper : Keeper {
    override val permit = MutableStateFlow<Permit?>(null)
    override fun ask(metered: Boolean, bytes: Long?) = Unit
    override fun rest() = Unit
    override fun callOff() = Unit
}

/** What the notification says. [about] is which show it is of, and [cancels] the download its button takes off the list. */
data class Notice(val title: String, val about: String, val text: String, val percent: Int?, val moves: Boolean, val cancels: String?)

/** A server that doesn't answer isn't waited for longer than this. */
private val PATIENCE = 10.minutes

/** Whether it runs, or would by itself as soon as there is a network and its server answers. */
val Download.goesOn
    get() = when (state) {
        DownloadState.QUEUED, DownloadState.RUNNING -> true
        DownloadState.WAITING -> problem == null || problem == DownloadProblem.Network
        DownloadState.PAUSED, DownloadState.FAILED, DownloadState.DONE -> false
    }

/** Titles that are kept on this device. The core fetches them; this says when it may. */
class Downloads(private val core: AppCore, val net: StateFlow<Net>, private val keeper: Keeper, private val findPlaces: () -> List<Place>) {
    private val listed = MutableStateFlow<List<Download>?>(null)

    /** In the order they are fetched. `null` until it was read. */
    val list = listed.asStateFlow()
    private val meteredNow = MutableStateFlow<Boolean?>(null)

    /** Whether networks that cost by the byte may be used. */
    val metered = meteredNow.asStateFlow()
    val permit get() = keeper.permit
    val onScreen = MutableStateFlow(false)

    /** Where downloads can be kept, as of the last look. */
    var places by mutableStateOf(emptyList<Place>())
        private set

    /** Where new ones go. `null` while that storage isn't there. */
    var place by mutableStateOf<Place?>(null)
        private set

    suspend fun lookAtPlaces() {
        core.events.attempt {
            val chosen = core.ask { downloadFolder() }
            val found = withContext(Dispatchers.IO) { findPlaces() }
            places = found
            place = if (chosen == null) found.firstOrNull() else found.find { it.folder == chosen }
        }
    }

    fun keepIn(place: Place): Job = core.outlasting {
        core.events.attempt { core.ask { setDownloadFolder(place.folder) } }
        lookAtPlaces()
    }

    fun pause(id: String): Job = core.act { pauseDownload(id) }
    fun pauseAll(): Job = core.act { pauseDownloads() }
    fun resumeAll(): Job = core.act { downloads().filter { it.state == DownloadState.PAUSED }.forEach { resumeDownload(it.id) } }
    fun resume(id: String): Job = core.act { resumeDownload(id) }
    fun update(id: String): Job = core.act { updateDownload(id) }
    fun remove(id: String): Job = core.act { removeDownload(id) }

    fun setMetered(on: Boolean): Job = core.act {
        setDownloadsOnMetered(on)
        meteredNow.value = on
    }

    /** Whether the core may fetch something now. */
    private val allowed = combine(net, metered, permit, onScreen) { net, metered, permit, onScreen ->
        net.serves(metered == true) && (permit != null || onScreen)
    }.distinctUntilChanged()

    /** What the system has to know: whether something is to be fetched, and on which networks. */
    private data class Need(val any: Boolean, val metered: Boolean, val onScreen: Boolean, val permit: Permit?)

    private val need = combine(list.filterNotNull(), metered.filterNotNull(), onScreen, permit) { all, metered, onScreen, permit ->
        Need(all.any { it.goesOn }, metered, onScreen, permit)
    }.distinctUntilChanged()

    /** Works as long as the app does. */
    suspend fun run(): Unit = coroutineScope {
        launch { core.events.attempt { meteredNow.value = core.ask { downloadsOnMetered() } } }
        launch { core.events.downloads.collect { core.events.attempt { listed.value = core.ask { downloads() } } } }
        launch { allowed.collect { now -> core.events.attempt { core.ask { letDownloadsRun(now) } } } }
        launch {
            need.collect { need ->
                when {
                    !need.any -> keeper.callOff()
                    need.onScreen && need.permit?.metered != need.metered -> keeper.ask(need.metered, listed.value.orEmpty().left())
                }
            }
        }
        launch {
            combine(list.filterNotNull(), permit) { all, permit -> permit to all.sumOf { it.received } }.distinctUntilChanged()
                .collectLatest { (permit, _) ->
                    if (permit == null) return@collectLatest
                    delay(PATIENCE)
                    keeper.rest()
                }
        }
    }

    /** What to tell while it works, with [size] to write a number of bytes. */
    fun notices(size: (Long) -> String): Flow<Notice> =
        combine(list.filterNotNull(), net, metered) { all, net, metered -> notice(all, net, metered == true, size) }.distinctUntilChanged()
}

fun Net.serves(metered: Boolean) = this == Net.FREE || this == Net.METERED && metered

/** How many bytes are still to come. Not known unless it is for all of them. */
fun List<Download>.left(): Long? = filter { it.goesOn }.takeIf { it.isNotEmpty() }?.fold(0L as Long?) { sum, one ->
    val size = one.size
    if (sum == null || size == null) null else sum + (size.toLong() - one.received.toLong()).coerceAtLeast(0)
}

fun notice(all: List<Download>, net: Net, metered: Boolean, size: (Long) -> String): Notice {
    val coming = all.filter { it.goesOn }
    val now = coming.find { it.state == DownloadState.RUNNING } ?: coming.firstOrNull()
        ?: return Notice(tr("Downloads"), "", tr("Getting ready"), null, moves = false, cancels = null)
    val total = now.size?.toLong()?.takeIf { it > 0 }
    val received = now.received.toLong()
    val text = when {
        !net.serves(metered) -> if (net == Net.METERED) tr("Waiting for Wi-Fi") else tr("Waiting for a network")
        now.state == DownloadState.WAITING -> tr("Waiting for the server")
        now.state != DownloadState.RUNNING || received == 0L || total == null -> tr("Getting ready")
        else -> trf("{} of {}", size(received), size(total))
    }
    val more = if (coming.size > 1) trf("and {} more", coming.size - 1) else null
    return Notice(
        now.title, now.subtitle, listOfNotNull(text, more).joinToString(" • "),
        percent = total?.let { (received * 100 / it).toInt().coerceIn(0, 100) },
        moves = now.state == DownloadState.RUNNING, cancels = now.id,
    )
}
