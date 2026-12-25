package io.github.denindavis01.crustyfin

import androidx.compose.runtime.snapshots.Snapshot
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemotePlaying
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.ui.Doing
import io.github.denindavis01.crustyfin.ui.RemoteModel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancel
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

/** The phone controlling other devices. */
@OptIn(ExperimentalCoroutinesApi::class)
class RemoteTest {
    private val main = StandardTestDispatcher()
    private val core = FakeCore()
    private lateinit var app: AppCore

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    private fun device(id: String, playing: RemotePlaying?) = RemoteDevice(id, "The $id", playing, null)

    /** What the PC plays from now on. */
    private fun pc(playing: RemotePlaying?) {
        core.devices = core.devices.filter { it.id != "pc" } + device("pc", playing)
    }

    private fun check(what: suspend TestScope.() -> Unit) = runTest(main) {
        app = AppCore(core, core.events, backgroundScope, main)
        what()
    }

    /** Opens the page of the PC and runs a test on it. */
    private fun page(what: suspend TestScope.(RemoteModel) -> Unit) = check {
        app.devices.ask()
        val model = RemoteModel(app, "pc", "The pc") { testScheduler.currentTime }
        try {
            backgroundScope.launch { model.watch() }
            runCurrent()
            what(model)
        } finally {
            model.viewModelScope.cancel()
        }
    }

    /** Changes to what is shown are only noticed once they are sent around, which a screen does with each frame. */
    private fun TestScope.passes(millis: Long) {
        Snapshot.sendApplyNotifications()
        runCurrent()
        advanceTimeBy(millis)
        runCurrent()
    }

    private fun said() = core.events.messages.tryReceive().getOrNull()?.text

    // Which devices there are

    @Test fun `the line shows one that plays, and stays with it`() = check {
        core.devices = listOf(device("a", remotePlaying("m1").copy(paused = true)), device("b", remotePlaying("m2")), device("c", null))
        app.devices.ask()
        assertEquals("b", app.devices.playing?.id)
        core.devices = listOf(device("a", remotePlaying("m1")), device("b", remotePlaying("m2").copy(paused = true)))
        app.devices.ask()
        assertEquals("b", app.devices.playing?.id)
        core.devices = listOf(device("a", remotePlaying("m1")), device("b", null))
        app.devices.ask()
        assertEquals("a", app.devices.playing?.id)
        core.devices = listOf(device("a", remotePlaying("m1").copy(controllable = false)))
        app.devices.ask()
        assertNull(app.devices.playing)
    }

    @Test fun `another account has other devices`() = check {
        core.devices = listOf(device("pc", remotePlaying("m1")))
        app.devices.ask()
        app.devices.play(PlayOrder(key("m2")), Shown("Title m2", "", null), core.devices[0])
        runCurrent()
        core.devices = emptyList()
        app.devices.forget()
        assertNull(app.devices.playing)
        runCurrent()
        assertEquals(listOf("play m2 on pc", "call off"), core.sent)
        assertNull(app.devices.onItsWay)
    }

    @Test fun `a late answer does not bring back what is over`() = check {
        core.devices = listOf(device("pc", remotePlaying("m1")))
        app.devices.ask()
        val slow = CompletableDeferred<Unit>().also { core.slow = it }
        backgroundScope.launch { app.devices.ask() }
        runCurrent()
        core.devices = listOf(device("pc", null))
        app.devices.heard("pc", null)
        slow.complete(Unit)
        runCurrent()
        assertNull(app.devices.playing)
        assertEquals(listOf(null), app.devices.known.map { it.playing })
        assertEquals(listOf("m1"), core.ended)
    }

    // Did it arrive?

    @Test fun `what is pressed shows at once, and then what the device says`() {
        pc(remotePlaying("m1"))
        page { model ->
            assertEquals(Doing.PLAYS, model.doing)
            model.togglePause()
            assertEquals(true, model.playing?.paused)
            // It hasn't come to it by the first answer.
            passes(500)
            assertEquals(true, model.playing?.paused)
            pc(remotePlaying("m1", "2").copy(paused = true, volume = 55))
            passes(600)
            assertEquals(true, model.playing?.paused)
            assertEquals(55, model.playing?.volume)
            passes(10_000)
            assertNull(said())
            assertEquals(listOf("${RemoteCommand.Pause}"), core.sent)
        }
    }

    @Test fun `a device that does not answer is shown as it was`() {
        pc(remotePlaying("m1"))
        page { model ->
            model.togglePause()
            passes(3_900)
            assertNull(said())
            passes(200)
            assertEquals("The pc didn't respond", said())
            assertEquals(false, model.playing?.paused)
            passes(10_000)
            assertNull(said())
        }
    }

    @Test fun `the position moves along, and follows the device when that is somewhere else`() {
        pc(remotePlaying("m1"))
        page { model ->
            pc(remotePlaying("m1").copy(positionSecs = 61.0))
            passes(1_000)
            assertEquals(61.0, model.position, 0.01)
            pc(remotePlaying("m1", "2").copy(positionSecs = 300.0))
            passes(1_500)
            assertEquals(300.0, model.position, 1.0)
        }
    }

    @Test fun `dragging the volume sends it now and then, and where it ends`() {
        pc(remotePlaying("m1"))
        page { model ->
            for (percent in 41..60) {
                model.setVolume(percent)
                passes(20)
            }
            passes(200)
            assertEquals(60, model.playing?.volume)
            assertTrue("${core.sent}", core.sent.size in 3..5)
            assertEquals("${RemoteCommand.Volume(60.0)}", core.sent.last())
            // There is nothing left to change.
            pc(null)
            passes(3_000)
            val sent = core.sent.size
            model.volumeBy(5)
            passes(5_000)
            assertEquals(sent, core.sent.size)
            assertNull(said())
        }
    }

    // When it stops

    @Test fun `only its own Stop closes the page`() {
        pc(remotePlaying("m1"))
        page { model ->
            pc(null)
            passes(3_000)
            assertEquals(Doing.NOTHING, model.doing)
            assertFalse(model.closed)
            assertEquals(listOf("m1"), core.ended)
            pc(remotePlaying("m2", "2"))
            passes(3_000)
            assertEquals("Title m2", model.title?.title)
            core.onSent = { pc(null) }
            model.stop()
            passes(500)
            assertTrue(model.closed)
            assertNull(app.devices.playing)
        }
    }

    @Test fun `a Stop that does nothing is said`() {
        pc(remotePlaying("m1"))
        page { model ->
            model.stop()
            passes(5_000)
            assertEquals("The pc didn't respond", said())
            assertFalse(model.closed)
            assertEquals(Doing.PLAYS, model.doing)
        }
    }

    @Test fun `the next episode may take a while, and come from another server`() {
        pc(remotePlaying("e1", episode = true))
        page { model ->
            pc(null)
            passes(6_000)
            assertEquals(Doing.BETWEEN_EPISODES, model.doing)
            assertEquals("Title e1", model.title?.title)
            pc(remotePlaying("e2", "2", server = "other", episode = true))
            passes(1_500)
            assertEquals(Doing.PLAYS, model.doing)
            assertEquals("other", model.playing?.session?.serverId)
            // This time none comes.
            pc(null)
            passes(14_000)
            assertEquals(Doing.NOTHING, model.doing)
            core.devices = emptyList()
            passes(3_000)
            assertEquals(Doing.GONE, model.doing)
        }
    }

    @Test fun `a device that is gone for a moment keeps its page`() {
        pc(remotePlaying("m1"))
        page { model ->
            core.devices = emptyList()
            passes(6_000)
            assertEquals(Doing.PLAYS, model.doing)
            pc(remotePlaying("m1", "2"))
            passes(3_000)
            core.devices = emptyList()
            passes(9_000)
            assertEquals(Doing.PLAYS, model.doing)
            passes(5_000)
            assertEquals(Doing.GONE, model.doing)
        }
    }

    // On its way

    @Test fun `the page follows a title to another device`() {
        pc(remotePlaying("m1"))
        core.devices += device("tv", null)
        page { model ->
            model.moveTo(device("tv", null))
            passes(100)
            assertEquals("tv", model.id)
            assertEquals("Title m1", model.title?.title)
            assertEquals("pc", model.onItsWay?.from?.id)
            assertEquals(listOf("move pc to tv"), core.sent)
            core.devices = listOf(device("pc", null), device("tv", remotePlaying("m1", "2")))
            core.arrival.complete(true)
            passes(100)
            assertNull(model.onItsWay)
            assertEquals(Doing.PLAYS, model.doing)
            assertEquals("The tv", model.name)
            assertEquals("tv", app.devices.playing?.id)
        }
    }

    @Test fun `the page goes back when the title does not get there`() {
        pc(remotePlaying("m1"))
        core.devices += device("tv", null)
        page { model ->
            model.moveTo(device("tv", null))
            passes(100)
            pc(remotePlaying("m1", "2").copy(paused = true))
            core.arrival.completeExceptionally(failure("The tv didn't start it"))
            passes(100)
            assertEquals("pc", model.id)
            assertEquals(true, model.playing?.paused)
            assertEquals("The tv didn't start it", said())
        }
    }

    @Test fun `a title that was called off leaves nothing to show`() {
        pc(null)
        check {
            app.devices.ask()
            app.devices.play(PlayOrder(key("m1")), Shown("Title m1", "", null), core.devices[0])
            val model = RemoteModel(app, "pc", "The pc") { testScheduler.currentTime }
            backgroundScope.launch { model.watch() }
            passes(5_000)
            assertEquals("Title m1", model.title?.title)
            assertEquals(Doing.ASKING, model.doing)
            model.callOff()
            passes(100)
            assertTrue(model.closed)
            model.viewModelScope.cancel()
        }
    }
}
