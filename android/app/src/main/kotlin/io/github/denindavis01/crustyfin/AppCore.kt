package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.CrustyCoreInterface
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The core as the screens use it. */
class AppCore(
    private val core: CrustyCoreInterface,
    val events: AppEvents,
    /** Outlives the screens. */
    private val lasting: CoroutineScope,
    private val background: CoroutineDispatcher = Dispatchers.Default,
    net: StateFlow<Net> = MutableStateFlow(Net.NONE),
    keeper: Keeper = NoKeeper,
    places: () -> List<Place> = { emptyList() },
) {
    val devices = Devices(this)
    val updates = Updates(this)
    val downloads = Downloads(this, net, keeper, places)

    /** Asks the core something. Unpacking a long answer takes a while, so not on the main thread. */
    suspend fun <T> ask(question: suspend CrustyCoreInterface.() -> T): T =
        withContext(background) { core.question() }

    /** Changes something even if the screen is closed meanwhile, and shows what went wrong. */
    fun act(change: suspend CrustyCoreInterface.() -> Unit): Job = outlasting { events.attempt { ask(change) } }

    /** Work that goes on when the screen it was begun on is closed. */
    fun outlasting(work: suspend () -> Unit): Job = lasting.launch { work() }
}
