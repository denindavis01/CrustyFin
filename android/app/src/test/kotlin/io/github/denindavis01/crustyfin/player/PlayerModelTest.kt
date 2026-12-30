package io.github.denindavis01.crustyfin.player

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.unit.IntSize
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.FakeCore
import io.github.denindavis01.crustyfin.FakeEngine
import io.github.denindavis01.crustyfin.FakeLoudness
import io.github.denindavis01.crustyfin.FakeOrder
import io.github.denindavis01.crustyfin.FakePlayback
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.PlayChapter
import io.github.denindavis01.crustyfin.core.PlayCue
import io.github.denindavis01.crustyfin.core.PlayMoment
import io.github.denindavis01.crustyfin.core.PlayStream
import io.github.denindavis01.crustyfin.core.Playback
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.VersionKey
import io.github.denindavis01.crustyfin.failure
import io.github.denindavis01.crustyfin.key
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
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
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PlayerModelTest {
    private val main = StandardTestDispatcher()
    private val engine = FakeEngine()
    private val core = FakeCore()
    private val playback get() = core.playback
    private lateinit var model: PlayerModel

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    private lateinit var app: AppCore

    /** Opens the player and runs a test on it. */
    private fun check(core: FakeCore = this.core, order: PlayOrder = PlayOrder(key("a")), what: suspend TestScope.() -> Unit) = runTest(main) {
        app = AppCore(core, core.events, backgroundScope, main)
        model = PlayerModel(
            app, engine, order, { DeviceCaps(emptyList(), emptyList(), false) },
            CoroutineScope(main + Job()), loudness,
        )
        try {
            runCurrent()
            what()
        } finally {
            model.close()
        }
    }

    private fun TestScope.shows() {
        engine.loaded()
        runCurrent()
        playback.told.clear()
        engine.told.clear()
    }

    // Other devices

    private val tv = RemoteDevice("tv", "Bedroom TV", null, null)

    @Test fun `it goes on where another device was`() = check(order = PlayOrder(key("a"), takenFrom = "tv")) {
        assertEquals(listOf("take tv"), core.sent)
        assertEquals(listOf("open a/file 0"), engine.told)
    }

    @Test fun `it stays paused until another device plays it, and then closes`() = check {
        shows()
        engine.position = 9_000
        model.handOver(tv)
        runCurrent()
        assertEquals(listOf("paused 9", "to tv at 9"), playback.told)
        assertEquals("Title a", model.leaving?.title?.title)
        // As from a headset.
        model.togglePause()
        model.playNext()
        runCurrent()
        assertFalse(engine.playing)
        playback.arrival.complete(true)
        runCurrent()
        assertTrue(model.closed)
        assertEquals(tv, app.devices.opening)
        assertEquals("stop 9 of 100", playback.told.last())
        assertFalse("call off" in core.sent)
    }

    @Test fun `it stays when it does not get to the other device`() = check {
        shows()
        model.handOver(tv)
        runCurrent()
        playback.arrival.completeExceptionally(failure("Bedroom TV didn't start it"))
        runCurrent()
        assertNull(model.leaving)
        assertFalse(model.closed)
        assertNull(app.devices.opening)
        assertEquals("Bedroom TV didn't start it", core.said())
        model.togglePause()
        assertTrue(engine.playing)
    }

    @Test fun `closing the player calls it off`() = check {
        shows()
        model.handOver(tv)
        runCurrent()
        model.close()
        runCurrent()
        assertEquals(listOf("call off"), core.sent)
    }

    private fun FakeCore.said() = events.messages.tryReceive().getOrNull()?.text

    // Controlled by a remote

    private var loudness: Loudness? = null

    @Test fun `it does what a remote asks`() = check {
        shows()
        engine.position = 50_000
        engine.play()
        playback.told.clear()
        listOf(
            RemoteCommand.Pause, RemoteCommand.PlayPause, RemoteCommand.SkipBack, RemoteCommand.SkipForward,
            RemoteCommand.SeekTo(20.0), RemoteCommand.Previous,
        ).forEach(model::obey)
        assertEquals(1, model.pausedFromAfar)
        assertEquals(listOf("paused 50", "resumed 50", "time 40", "time 50", "time 20", "time 0"), playback.told)
        model.obey(RemoteCommand.Audio(2))
        model.obey(RemoteCommand.Subtitles(4))
        runCurrent()
        assertEquals("choose 2 4", engine.told.last())
        model.obey(RemoteCommand.Subtitles(null))
        runCurrent()
        assertEquals("choose 2 null", engine.told.last())
        model.obey(RemoteCommand.Stop)
        assertTrue(model.closed)
    }

    @Test fun `a remote gets an answer when there is nothing to do, and one is enough`() = check {
        shows()
        engine.play()
        playback.told.clear()
        listOf(
            RemoteCommand.Resume, RemoteCommand.Next, RemoteCommand.Audio(9), RemoteCommand.Subtitles(9),
            RemoteCommand.Volume(10.0), RemoteCommand.ToggleFullscreen,
        ).forEach {
            model.obey(it)
            runCurrent()
            assertEquals("$it", emptyList<String>(), playback.told)
            advanceTimeBy(301)
            assertEquals("$it", listOf("time 0"), playback.told)
            playback.told.clear()
        }
        model.obey(RemoteCommand.Pause)
        advanceTimeBy(1_000)
        assertEquals(listOf("paused 0"), playback.told)
    }

    @Test fun `a remote is told nothing before the first picture`() = check {
        model.obey(RemoteCommand.Pause)
        model.obey(RemoteCommand.SeekTo(20.0))
        model.tellAgain()
        advanceTimeBy(1_000)
        assertEquals(emptyList<String>(), playback.told)
        assertEquals(listOf("open a/file 0"), engine.told)
    }

    @Test fun `it says how loud the device is, whoever changes that`() {
        val loudness = FakeLoudness().also { this.loudness = it }
        check {
            assertEquals(listOf("sound 40"), playback.told)
            shows()
            model.obey(RemoteCommand.Volume(60.0))
            model.obey(RemoteCommand.VolumeBy(-5.0))
            model.obey(RemoteCommand.Mute(null))
            model.obey(RemoteCommand.Mute(false))
            assertEquals(listOf("sound 60", "sound 55", "sound 55 muted", "sound 55"), playback.told.filter { "sound" in it })
            playback.told.clear()
            loudness.percent = 80
            advanceTimeBy(300)
            assertEquals(listOf("sound 80", "time 0"), playback.told)
        }
    }

    @Test fun `what a remote sends plays`() = check(order = PlayOrder(key("a"), sent = FakeOrder(title = key("a")))) {
        assertEquals(listOf("sent a"), core.sent)
        assertEquals(listOf("open a/file 0"), engine.told)
    }

    @Test fun `what a remote sends doesn't play once this device can't be controlled`() {
        val sent = FakeOrder(title = key("a")).apply { current = false }
        check(order = PlayOrder(key("a"), sent = sent)) {
            assertTrue(model.closed)
            assertNull(model.problem)
            assertEquals(listOf("release"), engine.told)
        }
    }

    // What the server hears

    @Test fun `the server hears of it from the first picture`() {
        core.playback = FakePlayback(start = 40.0)
        check {
            assertEquals(listOf("open a/file 40000"), engine.told)
            engine.pause()
            engine.play()
            advanceTimeBy(30_000)
            assertEquals(emptyList<String>(), playback.told)
            engine.loaded()
            assertEquals(listOf("started 40"), playback.told)
            // As after a change of size, or coming back to the app.
            engine.loaded()
            assertEquals(listOf("started 40"), playback.told)
        }
    }

    @Test fun `it is told the position every ten seconds and at each change`() = check {
        shows()
        engine.position = 9_000
        advanceTimeBy(10_100)
        assertEquals(listOf("time 9"), playback.told)
        engine.pause()
        model.goTo(50.0)
        engine.play()
        assertEquals(listOf("time 9", "paused 9", "time 50", "resumed 50"), playback.told)
        model.close()
        runCurrent()
        assertEquals("stop 50 of 100", playback.told.last())
        assertEquals("release", engine.told.last())
    }

    @Test fun `closing before the first picture still ends it on the server`() = check {
        model.close()
        runCurrent()
        assertEquals(listOf("stop 0 of 100"), playback.told)
        assertTrue(model.closed)
        model.close()
        runCurrent()
        assertEquals(1, playback.told.size)
    }

    @Test fun `closing while the server is asked plays nothing`() {
        val gate = CompletableDeferred<Unit>()
        val slow = object : FakeCore() {
            override suspend fun play(item: ItemKey, version: VersionKey?, page: ULong?, fromStart: Boolean, device: DeviceCaps): Playback {
                gate.await()
                return playback
            }
        }
        check(slow) {
            model.close()
            gate.complete(Unit)
            runCurrent()
            assertEquals(listOf("release"), engine.told)
        }
    }

    // The app goes away and comes back

    @Test fun `it pauses while the app is away`() = check {
        shows()
        engine.position = 20_000
        model.onBackground()
        assertFalse(engine.playing)
        assertEquals(listOf("paused 20"), playback.told)
        advanceTimeBy(60_000)
        assertEquals(1, playback.told.size)
        model.onForeground()
        assertTrue(engine.playing)
        assertEquals("resumed 20", playback.told.last())
    }

    @Test fun `what was paused stays paused after coming back`() = check {
        shows()
        engine.pause()
        model.onBackground()
        model.onForeground()
        assertFalse(engine.playing)
    }

    @Test fun `a decoder taken away meanwhile is no problem`() = check {
        shows()
        model.onBackground()
        model.onStopped(Trouble.FORMAT)
        runCurrent()
        assertEquals(emptyList<String>(), engine.told)
        assertNull(model.problem)
        model.onForeground()
        assertEquals(listOf("retry"), engine.told)
        assertFalse(playback.converted)
    }

    // Trouble

    @Test fun `what this device can't play is converted, once`() = check {
        engine.position = 7_000
        model.onStopped(Trouble.FORMAT)
        runCurrent()
        assertEquals("open a/converted 7000", engine.told.last())
        engine.loaded()
        model.onStopped(Trouble.FORMAT)
        runCurrent()
        assertEquals("This device can't play this video", model.problem?.text)
        assertNull(model.problem?.again)
        assertEquals("stop 7 of 100 failed", playback.told.last())
        model.close()
        runCurrent()
        assertEquals("stop 7 of 100 failed", playback.told.last())
    }

    @Test fun `a lost connection waits for the viewer`() = check {
        shows()
        model.onStopped(Trouble.CONNECTION)
        assertNotNull(model.problem)
        advanceTimeBy(60_000)
        assertEquals(listOf("paused 0"), playback.told + engine.told)
        model.problem!!.again!!()
        assertEquals(listOf("paused 0", "time 0"), playback.told)
        assertEquals(listOf("retry"), engine.told)
        assertNull(model.problem)
        assertTrue(model.waiting)
    }

    @Test fun `it goes on without subtitles that don't load`() = check {
        shows()
        model.pickSubtitle(4)
        runCurrent()
        engine.told.clear()
        model.onStopped(Trouble.SUBTITLES)
        runCurrent()
        assertEquals("The subtitles didn't load", core.said())
        assertEquals(listOf("choose 1 null", "retry"), engine.told)
        assertNull(model.problem)
    }

    @Test fun `subtitles that can't be turned off don't make it try forever`() {
        core.playback = object : FakePlayback() {
            override suspend fun pick(audio: Int?, subtitle: Int?, drawn: Boolean, positionSecs: Double): PlayStream {
                if (subtitle == null) throw failure("The server doesn't answer")
                return super.pick(audio, subtitle, drawn, positionSecs)
            }
        }
        check {
            shows()
            model.pickSubtitle(4)
            runCurrent()
            engine.told.clear()
            model.onStopped(Trouble.SUBTITLES)
            runCurrent()
            assertEquals(emptyList<String>(), engine.told)
            assertNotNull(model.problem?.again)
        }
    }

    @Test fun `a title that can't start can be tried again`() {
        var fails = true
        val flaky = object : FakeCore() {
            override suspend fun play(item: ItemKey, version: VersionKey?, page: ULong?, fromStart: Boolean, device: DeviceCaps): Playback =
                if (fails) throw failure("The server doesn't answer") else playback
        }
        check(flaky) {
            assertEquals("The server doesn't answer", model.problem?.text)
            fails = false
            model.problem!!.again!!()
            runCurrent()
            assertNull(model.problem)
            assertEquals(listOf("open a/file 0"), engine.told)
        }
    }

    // Tracks

    @Test fun `only another address loads the video again`() = check {
        shows()
        engine.position = 30_000
        model.pickSubtitle(3)
        runCurrent()
        assertEquals(listOf("choose 1 3"), engine.told)
        assertEquals(listOf("pick 1 3", "time 30"), playback.told)
        model.pickSubtitle(3, drawn = true)
        runCurrent()
        assertEquals("open a/drawn 30000", engine.told.last())
        assertTrue(model.waiting)
        // The same viewing goes on.
        engine.loaded()
        assertFalse(playback.told.any { it.startsWith("started") })
    }

    @Test fun `sound and subtitles chosen right after each other both count`() = check {
        shows()
        model.pickSound(2)
        model.pickSubtitle(4)
        runCurrent()
        assertEquals("choose 2 4", engine.told.last())
    }

    // Quality

    private val five = 5_000_000u

    /** Plays in a lower quality from 30 seconds on. */
    private fun TestScope.lowered() {
        shows()
        engine.position = 30_000
        model.pickQuality(five)
        runCurrent()
        shows()
    }

    @Test fun `another quality goes on from the same place`() = check {
        shows()
        engine.position = 30_000
        model.pickQuality(five)
        runCurrent()
        assertEquals(listOf("quality 5000000", "time 30"), playback.told)
        assertEquals(listOf("open a/5000000 30000"), engine.told)
        engine.loaded()
        model.pickQuality(null)
        runCurrent()
        assertEquals("open a/file 30000", engine.told.last())
        assertFalse(playback.told.any { it.startsWith("started") })
    }

    @Test fun `a lower quality that breaks off goes on as the original, each time`() = check {
        for (breaks in listOf({ model.onStopped(Trouble.CONNECTION) }, { model.onEnded() })) {
            lowered()
            engine.position = 60_000
            breaks()
            runCurrent()
            assertEquals(listOf("give up"), playback.told)
            assertEquals(listOf("open a/file 60000"), engine.told)
            assertEquals("The original plays", core.said())
            assertFalse(model.closed)
        }
        // The original is never given up.
        model.onStopped(Trouble.CONNECTION)
        assertNotNull(model.problem)
    }

    @Test fun `a lower quality that ends where the title does is over`() = check {
        lowered()
        engine.position = 95_000
        model.onEnded()
        runCurrent()
        assertTrue(model.closed)
    }

    @Test fun `a lower quality that stops loading goes on as the original`() = check {
        lowered()
        engine.play()
        engine.listener!!.onWaiting(true)
        repeat(5) {
            advanceTimeBy(20_000)
            engine.buffered += 1_000
        }
        model.togglePause()
        advanceTimeBy(60_000)
        assertEquals("a/5000000", engine.stream?.url)
        model.togglePause()
        advanceTimeBy(29_000)
        assertEquals("a/5000000", engine.stream?.url)
        advanceTimeBy(2_000)
        assertEquals("a/file", engine.stream?.url)
        engine.listener!!.onWaiting(true)
        advanceTimeBy(60_000)
        assertEquals(1, playback.told.count { it == "give up" })
    }

    @Test fun `a lower quality is tried again when the app comes back`() = check {
        lowered()
        model.onBackground()
        model.onStopped(Trouble.CONNECTION)
        runCurrent()
        assertEquals(emptyList<String>(), engine.told)
        model.onForeground()
        assertEquals(listOf("retry"), engine.told)
        assertFalse("give up" in playback.told)
    }

    @Test fun `without an answer about the original the viewer can ask again`() {
        var answers = false
        core.playback = object : FakePlayback() {
            override suspend fun giveUpLimit(positionSecs: Double): PlayStream? =
                if (answers) super.giveUpLimit(positionSecs) else throw failure("The server doesn't answer")
        }
        check {
            lowered()
            model.onStopped(Trouble.CONNECTION)
            runCurrent()
            answers = true
            model.problem!!.again!!()
            runCurrent()
            assertEquals(listOf("open a/file 30000"), engine.told)
            assertNull(model.problem)
        }
    }

    // Seeking

    @Test fun `a step goes as far as the viewer wants`() {
        core.player = core.player.copy(backSecs = 5u, forwardSecs = 30u)
        check {
            shows()
            engine.position = 20_000
            assertEquals(30_000, model.aimBy(model.stepTo(1)))
            assertEquals(-5_000, model.aimBy(model.stepTo(-1)))
            model.land()
            assertEquals(listOf("seek 45000"), engine.told)
        }
    }

    @Test fun `a chapter before is this one's start, or the one before that near it`() {
        playback.parts = listOf(PlayChapter("One", 0.0), PlayChapter("Two", 30.0), PlayChapter("Three", 60.0))
        check {
            shows()
            engine.position = 40_000
            assertEquals("Three", model.toChapter(1)?.name)
            engine.position = 61_000
            assertEquals("Two", model.toChapter(-1)?.name)
            engine.position = 45_000
            assertEquals("Two", model.toChapter(-1)?.name)
            engine.position = 70_000
            assertNull(model.toChapter(1))
            assertEquals(listOf("seek 60000", "seek 30000", "seek 30000"), engine.told)
        }
    }

    @Test fun `holding the other side soon after goes back to where it began`() {
        playback.parts = listOf(PlayChapter("One", 0.0), PlayChapter("Two", 30.0), PlayChapter("Three", 60.0))
        playback.after = FakePlayback("b").apply { parts = playback.parts }
        check {
            shows()
            val holds = ChapterHolds(model)
            fun hold(at: Long, side: Int): String {
                engine.position = at
                advanceTimeBy(300)
                holds.go(side)
                return engine.told.last()
            }
            assertEquals("seek 30000", hold(12_000, 1))
            assertEquals("seek 60000", hold(34_000, 1))
            assertEquals("seek 34000", hold(65_000, -1))
            assertEquals("seek 12000", hold(35_000, -1))
            // Later it is a jump like any other.
            assertEquals("seek 30000", hold(12_000, 1))
            assertEquals("seek 30000", hold(45_000, -1))
            // And in the next episode there is nothing to go back to.
            assertEquals("seek 30000", hold(12_000, 1))
            model.playNext()
            runCurrent()
            shows()
            assertEquals("seek 30000", hold(38_000, -1))
        }
    }

    @Test fun `the brightness is only kept when that is wanted`() = check {
        shows()
        model.keepBrightness(0.4f)
        runCurrent()
        assertNull(core.player.brightness)
        core.player = core.player.copy(rememberBrightness = true)
        val remembers = PlayerModel(
            app, engine, PlayOrder(key("a")), { DeviceCaps(emptyList(), emptyList(), false) }, CoroutineScope(main + Job()), loudness,
        )
        runCurrent()
        remembers.keepBrightness(0.4f)
        runCurrent()
        assertEquals(0.4f, core.player.brightness)
        remembers.close()
    }

    @Test fun `a pinch sticks to the size without black bars`() = check {
        shows()
        // Wider than the video, so that filling it cuts off the top and the bottom.
        val zoom = Zoom(model, mutableStateOf(null)).apply { room = IntSize(2_400, 1_080) }
        assertEquals(1f, zoom.times)
        zoom.begin()
        zoom.by(1.03f)
        assertEquals("a tremble is no pinch", 1f, zoom.times)
        zoom.by(1.1f)
        assertEquals(1.133f, zoom.times, 0.001f)
        zoom.by(1.08f)
        assertTrue(zoom.fills)
        assertEquals(1.25f, zoom.times, 0.001f)
        zoom.by(1.2f)
        assertEquals(1.468f, zoom.times, 0.001f)
        zoom.by(9f)
        assertEquals(2f, zoom.times)
        zoom.by(0.1f)
        assertEquals(1f, zoom.times)
        zoom.end()
        // Filled, it stays so when the phone is turned.
        zoom.fill(true)
        zoom.room = IntSize(1_080, 2_400)
        assertEquals(3.95f, zoom.times, 0.01f)
    }

    @Test fun `steps add up to one seek`() = check {
        shows()
        engine.position = 20_000
        repeat(3) {
            model.aimBy(10_000)
            advanceTimeBy(300)
        }
        assertEquals(50_000L, model.aim)
        assertEquals(emptyList<String>(), engine.told)
        advanceTimeBy(300)
        assertEquals(listOf("seek 50000"), engine.told)
        assertNull(model.aim)
    }

    @Test fun `seeking stays inside the video and never goes the other way`() = check {
        shows()
        assertEquals(0L, model.aimBy(-10_000))
        assertEquals(0L, model.aim)
        assertEquals(95_000L, model.aimBy(500_000))
        assertEquals(95_000L, model.aim)
        model.land()
        engine.position = 98_000
        model.aimBy(10_000)
        assertEquals(98_000L, model.aim)
    }

    @Test fun `a chosen place wins over a step just before`() = check {
        shows()
        engine.position = 20_000
        model.aimBy(10_000)
        model.goTo(90.0)
        advanceTimeBy(1_000)
        assertEquals(listOf("seek 90000"), engine.told)
    }

    @Test fun `it doesn't seek in a video of unknown length`() {
        core.playback = object : FakePlayback() {
            override fun now() = super.now().copy(durationSecs = 0.0)
        }
        check {
            engine.listener?.onPicture()
            engine.position = 40_000
            model.aimBy(10_000)
            assertNull(model.aim)
            advanceTimeBy(5_000)
            assertEquals(emptyList<String>(), engine.told.filter { it.startsWith("seek") })
        }
    }

    // Skipping and the next episode

    @Test fun `it skips by itself when told to`() = check {
        shows()
        playback.now = PlayMoment(PlayCue.Skipped("Intro skipped", 5.0), 35.0, false)
        advanceTimeBy(300)
        assertEquals("seek 35000", engine.told.last())
        assertTrue(model.cue is PlayCue.Skipped)
    }

    @Test fun `nothing moves by itself while it is paused or sought`() = check {
        shows()
        playback.now = PlayMoment(PlayCue.Skip("Skip intro", 35.0, true), null, false)
        advanceTimeBy(300)
        assertTrue(playback.mayMove)
        model.aimBy(10_000)
        advanceTimeBy(300)
        assertFalse(playback.mayMove)
        engine.pause()
        model.goTo(50.0)
        // The button follows all the same.
        playback.now = PlayMoment(null, null, false)
        advanceTimeBy(300)
        assertFalse(playback.mayMove)
        assertNull(model.cue)
    }

    @Test fun `skipping a part isn't choosing what follows`() = check {
        shows()
        model.pass(35.0)
        assertEquals(emptyList<Double>(), playback.went)
        model.goTo(50.0)
        model.aimBy(10_000)
        model.land()
        assertEquals(listOf(50.0, 60.0), playback.went)
    }

    @Test fun `the end goes on to the next episode`() {
        val (first, second) = FakePlayback("a") to FakePlayback("b")
        first.after = second
        first.goesOn = true
        core.playback = first
        check {
            shows()
            assertEquals("Title b", model.next?.title)
            engine.position = 100_000
            model.onEnded()
            runCurrent()
            assertEquals(listOf("stop 100 of 100 ended"), first.told)
            assertEquals("Title b", model.playing?.title)
            assertEquals("open b/file 0", engine.told.last())
            engine.loaded()
            assertEquals(listOf("started 0"), second.told)
        }
    }

    @Test fun `a download says which episode isn't there to go on with`() = check {
        playback.downloaded = true
        playback.missing = "Episode 3 isn't on this device"
        shows()
        engine.position = 100_000
        model.onEnded()
        runCurrent()
        assertEquals("Episode 3 isn't on this device", core.said())
        assertTrue(model.closed)
    }

    @Test fun `a file that can't be read isn't blamed on the server`() = check {
        playback.stream().local = true
        shows()
        model.onStopped(Trouble.CONNECTION)
        assertEquals("The downloaded file can't be read", model.problem?.text)
        model.problem!!.again!!()
        assertEquals(listOf("retry"), engine.told)
    }

    @Test fun `the next episode can be called off until it is there`() {
        for (callOff in listOf({ model.stay() }, { model.goTo(50.0) })) {
            val gate = CompletableDeferred<Unit>()
            val second = FakePlayback("b")
            core.playback = object : FakePlayback() {
                override suspend fun playNext(): Playback {
                    gate.await()
                    return second
                }
            }
            playback.now = PlayMoment(null, null, true)
            check {
                engine.loaded()
                advanceTimeBy(300)
                playback.now = PlayMoment(null, null, false)
                callOff()
                gate.complete(Unit)
                runCurrent()
                assertEquals("Title a", model.playing?.title)
                assertEquals(listOf("stop 0 of 0"), second.told)
                assertFalse(model.closed)
            }
        }
    }

    /** What happens to this episode while the next one loads has nothing to do with that one. */
    private fun whileTheNextLoads(what: () -> Unit) {
        val gate = CompletableDeferred<Unit>()
        val second = object : FakePlayback("b") {
            init {
                picked = picked.copy(subtitle = 4)
            }
        }
        core.playback = object : FakePlayback() {
            override suspend fun playNext(): Playback {
                gate.await()
                return second
            }
        }
        check {
            shows()
            model.playNext()
            runCurrent()
            what()
            runCurrent()
            gate.complete(Unit)
            runCurrent()
            assertEquals("Title b", model.playing?.title)
            assertEquals(listOf("open b/file 0"), engine.told)
            assertEquals(emptyList<String>(), second.told)
            assertNull(model.problem)
        }
    }

    @Test fun `a track chosen while the next episode loads isn't chosen in that one`() = whileTheNextLoads { model.pickSound(2) }

    @Test fun `subtitles that fail while the next episode loads don't stop that one`() = whileTheNextLoads { model.onStopped(Trouble.SUBTITLES) }

    @Test fun `a video that fails while the next episode loads isn't put over that one`() = whileTheNextLoads { model.onStopped(Trouble.FORMAT) }

    @Test fun `a step back just before the end still counts`() = check {
        shows()
        engine.position = 99_000
        model.aimBy(-10_000)
        model.onEnded()
        runCurrent()
        assertEquals(listOf("seek 89000"), engine.told)
        assertFalse(model.closed)
    }

    @Test fun `the end closes the player when nothing follows`() = check {
        shows()
        engine.position = 100_000
        model.onEnded()
        runCurrent()
        assertEquals(listOf("stop 100 of 100 ended"), playback.told)
        assertTrue(model.closed)
    }

    @Test fun `a next episode that fails doesn't stop this one`() {
        core.playback = FakePlayback().apply { goesOn = true }
        check {
            shows()
            model.playNext()
            model.playNext()
            runCurrent()
            assertEquals(listOf("stay"), playback.told)
            assertEquals("There is no next episode", core.said())
            assertNull(core.said())
            assertFalse(model.closed)
            model.onEnded()
            runCurrent()
            assertTrue(model.closed)
        }
    }
}
