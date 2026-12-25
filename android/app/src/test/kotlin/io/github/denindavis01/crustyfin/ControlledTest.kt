package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.PlayerModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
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

@OptIn(ExperimentalCoroutinesApi::class)
class ControlledTest {
    private val main = StandardTestDispatcher()
    private val core = FakeCore()
    private val engine = FakeEngine()
    private val loudness = FakeLoudness()

    private val stage = object : Stage {
        override var order: PlayOrder? = null
        override var player: PlayerModel? = null
        override fun open(order: PlayOrder) {
            this.order = order
        }
    }
    private val controlled = Controlled(stage)

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    /** With a film from "server" on screen. */
    private fun check(what: suspend TestScope.() -> Unit) = runTest(main) {
        val app = AppCore(core, core.events, backgroundScope, main)
        val player = PlayerModel(
            app, engine, PlayOrder(key("a")), { DeviceCaps(emptyList(), emptyList(), false) },
            CoroutineScope(main + Job()), loudness,
        )
        stage.player = player
        backgroundScope.launch { controlled.run() }
        try {
            runCurrent()
            engine.loaded()
            runCurrent()
            core.playback.told.clear()
            what()
        } finally {
            player.close()
        }
    }

    private fun TestScope.asked(order: FakeOrder) {
        controlled.onOrder(order)
        runCurrent()
    }

    @Test fun `only a video from the server it came through obeys`() = check {
        asked(FakeOrder(RemoteCommand.Stop, server = "other"))
        assertFalse(stage.player!!.closed)
        asked(FakeOrder(RemoteCommand.Volume(60.0)))
        asked(FakeOrder(RemoteCommand.Stop))
        assertTrue(stage.player!!.closed)
        asked(FakeOrder(RemoteCommand.Volume(80.0)))
        assertEquals(60, loudness.percent)
    }

    @Test fun `what comes from a server that was left is dropped`() = check {
        asked(FakeOrder(RemoteCommand.Stop).apply { current = false })
        asked(FakeOrder(title = key("b")).apply { current = false })
        assertFalse(stage.player!!.closed)
        assertNull(stage.order)
    }

    @Test fun `stop calls off what the player hasn't come to yet`() = check {
        val sent = FakeOrder(title = key("b"))
        asked(sent)
        assertEquals(sent, stage.order?.sent)
        asked(FakeOrder(RemoteCommand.Stop, server = "other"))
        assertEquals(sent, stage.order?.sent)
        asked(FakeOrder(RemoteCommand.Stop))
        assertNull(stage.order)
    }

    @Test fun `it tells a server again that forgot what plays`() = check {
        controlled.onForgotten("other")
        runCurrent()
        assertEquals(emptyList<String>(), core.playback.told)
        controlled.onForgotten("server")
        runCurrent()
        assertEquals(listOf("time 0"), core.playback.told)
    }
}
