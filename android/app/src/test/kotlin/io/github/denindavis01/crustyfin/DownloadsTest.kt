package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadProblem
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.CardCopy
import io.github.denindavis01.crustyfin.core.LeftBehind
import io.github.denindavis01.crustyfin.ui.lines
import io.github.denindavis01.crustyfin.ui.of
import io.github.denindavis01.crustyfin.ui.status
import kotlin.time.Duration.Companion.minutes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** Gives a permit when the app is asked to, as the system does. */
private class FakeKeeper : Keeper {
    override val permit = MutableStateFlow<Permit?>(null)
    val asked = mutableListOf<Pair<Boolean, Long?>>()
    var gives = true
    var rests = 0

    override fun ask(metered: Boolean, bytes: Long?) {
        asked += metered to bytes
        if (gives) permit.value = Permit(metered)
    }

    override fun rest() {
        rests++
        permit.value = null
    }

    override fun callOff() {
        permit.value = null
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class DownloadsTest {
    private val main = StandardTestDispatcher()
    private val core = FakeCore()
    private val keeper = FakeKeeper()
    private val net = MutableStateFlow(Net.FREE)
    private val running = download("a", DownloadState.RUNNING, 400)

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    private fun TestScope.downloads(onScreen: Boolean = true): Downloads {
        val downloads = AppCore(core, core.events, backgroundScope, main, net, keeper).downloads
        downloads.onScreen.value = onScreen
        backgroundScope.launch { downloads.run() }
        runCurrent()
        return downloads
    }

    private fun TestScope.keep(vararg all: Download) {
        core.keep(*all)
        runCurrent()
    }

    @Test fun `the system is asked once there is something to fetch, and let go at the end`() = runTest(main) {
        downloads()
        assertTrue(keeper.asked.isEmpty())
        keep(running, download("b", DownloadState.QUEUED), download("c", DownloadState.PAUSED))
        assertEquals(listOf(false to 1600L), keeper.asked)
        keep(running.copy(received = 500uL), download("b", DownloadState.QUEUED))
        assertEquals("progress is no reason to ask again", 1, keeper.asked.size)
        keep(download("a", DownloadState.DONE, 1000))
        assertNull(keeper.permit.value)
    }

    @Test fun `off screen it runs only while the system allows it`() = runTest(main) {
        core.keep(running)
        val downloads = downloads()
        downloads.onScreen.value = false
        runCurrent()
        assertTrue(core.running)
        keeper.permit.value = null
        runCurrent()
        assertFalse(core.running)
        assertEquals("only an app on screen may ask", 1, keeper.asked.size)
        downloads.onScreen.value = true
        runCurrent()
        assertTrue(core.running)
        assertEquals(2, keeper.asked.size)
    }

    @Test fun `on screen it runs even when the system says no`() = runTest(main) {
        keeper.gives = false
        core.keep(running)
        downloads()
        assertTrue(core.running)
    }

    @Test fun `a job in an app the system started goes on without asking`() = runTest(main) {
        core.keep(running)
        keeper.permit.value = Permit(false)
        val downloads = downloads(onScreen = false)
        assertTrue(core.running)
        downloads.onScreen.value = true
        runCurrent()
        assertTrue(keeper.asked.isEmpty())
    }

    @Test fun `mobile data waits until it is allowed`() = runTest(main) {
        core.keep(running)
        val downloads = downloads()
        net.value = Net.METERED
        runCurrent()
        assertFalse(core.running)
        downloads.setMetered(true)
        runCurrent()
        assertTrue(core.running && core.onMetered)
        assertEquals("the system hears of other networks", listOf(false, true), keeper.asked.map { it.first })
        net.value = Net.NONE
        runCurrent()
        assertFalse(core.running)
    }

    @Test fun `a server that is gone isn't waited for all night`() = runTest(main) {
        val waiting = download("a", DownloadState.WAITING, 400, problem = DownloadProblem.Network)
        core.keep(waiting)
        keeper.permit.value = Permit(false)
        downloads(onScreen = false)
        advanceTimeBy(9.minutes)
        // It tries now and then, which brings nothing.
        keep(waiting.copy(state = DownloadState.RUNNING, problem = null))
        keep(waiting)
        assertEquals(0, keeper.rests)
        advanceTimeBy(2.minutes)
        assertEquals(1, keeper.rests)
    }

    @Test fun `what arrives keeps it going`() = runTest(main) {
        core.keep(running)
        keeper.permit.value = Permit(false)
        downloads(onScreen = false)
        repeat(5) {
            advanceTimeBy(9.minutes)
            keep(running.copy(received = 500uL + it.toUInt()))
        }
        assertEquals(0, keeper.rests)
    }

    @Test fun `what only a person can solve doesn't keep the app working`() = runTest(main) {
        core.keep(download("a", DownloadState.WAITING, problem = DownloadProblem.SignIn), download("b", DownloadState.WAITING, problem = DownloadProblem.Space(5uL, 1uL)))
        downloads()
        assertTrue(keeper.asked.isEmpty())
    }

    @Test fun `the bytes to come are known only when all sizes are`() {
        assertNull(emptyList<Download>().left())
        assertEquals(600L, listOf(running, download("b", DownloadState.DONE, 1000)).left())
        assertNull(listOf(running, download("b", DownloadState.QUEUED, size = null)).left())
    }

    @Test fun `the notification says what happens`() {
        val queued = download("b", DownloadState.QUEUED)
        fun text(vararg all: Download, net: Net = Net.FREE, metered: Boolean = false) = notice(all.toList(), net, metered) { "$it B" }
        val now = text(queued, running)
        assertEquals(Notice("Title a", "2020", "400 B of 1000 B • and 1 more", 40, moves = true, cancels = "a"), now)
        assertEquals("Waiting for Wi-Fi", text(queued, net = Net.METERED).text)
        assertEquals("400 B of 1000 B", text(running, net = Net.METERED, metered = true).text)
        assertEquals("Waiting for a network", text(queued, net = Net.NONE, metered = true).text)
        assertEquals("Waiting for the server", text(download("a", DownloadState.WAITING, problem = DownloadProblem.Network)).text)
        assertNull(text(download("a", DownloadState.RUNNING, 5, size = null)).percent)
        assertNull(text(download("a", DownloadState.PAUSED)).cancels)
    }

    @Test fun `a storage that is away stays the chosen one`() = runTest(main) {
        val (own, card) = Place("/own", "This device", 5) to Place("/card", "Card", 9)
        var there = listOf(own, card)
        val downloads = AppCore(core, core.events, backgroundScope, main, net, keeper) { there }.downloads
        suspend fun look() = downloads.lookAtPlaces().let { downloads.place }
        assertEquals("the device's own unless another is chosen", own, look())
        downloads.keepIn(card).join()
        assertEquals(card, downloads.place)
        there = listOf(own)
        assertNull("nothing goes elsewhere without a word", look())
        assertEquals("/card", core.folder)
        there = listOf(own, card)
        assertEquals(card, look())
    }

    @Test fun `a title is found by its version, or on whichever server it is`() {
        val a = download("a", DownloadState.DONE)
        val here = card("a")
        val other = card("b").copy(copies = listOf(CardCopy(a.key.serverId, a.key.itemId)))
        assertEquals(a, listOf(a).of(here))
        assertEquals(a, listOf(a).of(other))
        assertNull(listOf(a).of(card("b")))
        val known = a.copy(copies = listOf(CardCopy(card("b").key.serverId, "b")))
        assertEquals("its own server is away", known, listOf(known).of(card("b")))
        assertEquals(a, listOf(a).of(here, a.version))
        assertNull(listOf(a).of(here, a.version.copy(sourceId = "another")))
        assertNull(listOf(a).of(here, a.version.copy(serverId = "elsewhere")))
    }

    @Test fun `each download says how it is`() {
        fun Download.says(net: Net = Net.FREE) = status(net, false) { "$it B" }
        assertEquals("40% • 400 B of 1000 B" to false, running.says())
        assertEquals("Waiting for Wi-Fi" to false, running.says(Net.METERED))
        assertEquals("Waiting for a network" to false, running.says(Net.NONE))
        val done = download("a", DownloadState.DONE, 1000)
        assertEquals("1000 B • Watched" to false, done.copy(watched = true).says())
        assertEquals("1000 B • Newer file on the server" to false, done.copy(hasNewer = true).says())
        assertEquals("1000 B • No longer on the server" to false, done.copy(gone = true).says())
        assertEquals("Storage not connected" to true, done.copy(problem = DownloadProblem.StorageMissing).says())
        val waits = download("a", DownloadState.WAITING, problem = DownloadProblem.Storage)
        assertEquals("no network helps here", "The storage can't be written to" to true, waits.says(Net.NONE))
        assertEquals("Paused • 0 B" to false, download("a", DownloadState.PAUSED, size = null).says())
    }

    @Test fun `who leaves hears what would be lost`() {
        val left = LeftBehind(downloads = 2u, size = 70uL, unsent = 1u, someAway = true)
        val lines = left.lines(everyone = false) { "$it B" }
        assertEquals("There are 2 downloads on this device (70 B).", lines.first())
        assertEquals(4, lines.size)
        val all = left.copy(someAway = false).lines(everyone = true) { "$it B" }
        assertEquals(2, all.size)
        assertTrue(all.first().contains("all of its profiles"))
    }
}
