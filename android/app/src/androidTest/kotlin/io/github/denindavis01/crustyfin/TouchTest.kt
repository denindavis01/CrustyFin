package io.github.denindavis01.crustyfin

import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioManager
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.test.swipe
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.PlayChapter
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.PlayerModel
import io.github.denindavis01.crustyfin.player.PlayerScreen
import io.github.denindavis01.crustyfin.ui.Look
import io.github.denindavis01.crustyfin.ui.Palette
import io.github.denindavis01.crustyfin.ui.StartColors
import kotlin.math.roundToInt
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeFalse
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The player under a finger. */
class TouchTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()
    private val lasting = MainScope()
    private val fake = FakeCore()
    private val engine = FakeEngine()
    private lateinit var model: PlayerModel

    private val brightness get() = rule.activity.window.attributes.screenBrightness

    @Before fun start() {
        fake.playback = FakePlayback().apply { parts = listOf(PlayChapter("One", 0.0), PlayChapter("Two", 900.0), PlayChapter("Three", 2_000.0)) }
        val core = AppCore(fake, fake.events, lasting)
        rule.runOnUiThread {
            model = PlayerModel(core, engine, PlayOrder(key("a")), { DeviceCaps(emptyList(), emptyList(), false) })
        }
        rule.setContent { Look(Palette(StartColors), isTv = false) { PlayerScreen(model, core) } }
        rule.waitUntil(5_000) { engine.stream != null }
        rule.runOnUiThread {
            engine.position = 1_000_000
            engine.loaded()
            engine.duration = 6_000_000
        }
        rule.waitUntil(5_000) { model.duration == 6_000_000L && model.position == 1_000_000L }
        engine.told.clear()
    }

    @After fun end() {
        rule.runOnUiThread { model.close() }
        lasting.cancel()
    }

    /** From and to are parts of the screen's width and height. */
    private fun swipe(from: Offset, to: Offset, millis: Long) {
        rule.onAllNodes(isRoot()).onFirst().performTouchInput {
            swipe(Offset(width * from.x, height * from.y), Offset(width * to.x, height * to.y), millis)
        }
        rule.waitForIdle()
    }

    /** Where a swipe over half of the screen leads. */
    private fun sought(from: Float, to: Float, millis: Long): Long {
        engine.told.clear()
        rule.runOnUiThread { engine.position = 1_000_000 }
        rule.waitUntil(5_000) { model.position == 1_000_000L }
        swipe(Offset(from, 0.5f), Offset(to, 0.5f), millis)
        assertEquals("one seek, when the finger is gone: ${engine.told}", 1, engine.told.size)
        return engine.told.single().removePrefix("seek ").toLong() - 1_000_000
    }

    private fun tap(name: String) = rule.onAllNodes(hasContentDescription(name) or hasText(name)).onFirst().performClick()
    private fun there(name: String) = rule.onAllNodes(hasContentDescription(name) or hasText(name)).fetchSemanticsNodes().isNotEmpty()

    @Test fun aLongerSwipeSeeksMuchFurtherAndAFastOneFurtherStill() {
        val short = sought(0.4f, 0.5f, 500)
        val long = sought(0.3f, 0.7f, 2_000)
        assertTrue("short: $short", short in 1_000L..30_000L)
        assertTrue("long: $long, short: $short", long > 10 * short)
        assertEquals("both are slow", long.toDouble(), sought(0.3f, 0.7f, 3_000).toDouble(), long * 0.1)
        // Back there is only so much of the video before where it is.
        val fast = sought(0.4f, 0.6f, 60)
        val slow = sought(0.4f, 0.6f, 1_000)
        assertTrue("fast: $fast, slow: $slow", fast > 2 * slow)
        assertEquals(-fast.toDouble(), sought(0.6f, 0.4f, 60).toDouble(), fast * 0.1)
    }

    @Test fun aSwipeThatComesBackChangesNothing() {
        rule.onAllNodes(isRoot()).onFirst().performTouchInput {
            down(Offset(width * 0.3f, height * 0.5f))
            // So fast that the first bit of the way is already long.
            repeat(4) { moveBy(Offset(width * 0.1f, 0f)) }
            repeat(4) { moveBy(Offset(width * -0.1f, 0f)) }
            up()
        }
        rule.waitForIdle()
        assertTrue("${engine.told}", engine.told.isEmpty())
        assertEquals(null, model.aim)
    }

    @Test fun moreTapsOnOneSideAddUp() {
        fun tapRight() = rule.onAllNodes(isRoot()).onFirst().performTouchInput { click(Offset(width * 0.85f, height * 0.5f)) }
        rule.onAllNodes(isRoot()).onFirst().performTouchInput { doubleClick(Offset(width * 0.85f, height * 0.5f)) }
        rule.waitUntil(5_000) { there("+10 s") }
        tapRight()
        rule.waitUntil(5_000) { there("+20 s") }
        rule.waitUntil(5_000) { engine.told.isNotEmpty() }
        assertEquals(listOf("seek 1020000"), engine.told)
        rule.waitUntil(5_000) { !there("+20 s") }
        assertFalse("the taps don't show the controls", there("Pause") || there("Play"))
    }

    @Test fun aSwipeRightAfterTheTapsGoesOnFromThere() {
        rule.onAllNodes(isRoot()).onFirst().performTouchInput {
            doubleClick(Offset(width * 0.85f, height * 0.5f))
            advanceEventTime(100)
            swipe(Offset(width * 0.4f, height * 0.5f), Offset(width * 0.5f, height * 0.5f), 300)
        }
        rule.waitForIdle()
        assertEquals("${engine.told}", "seek 1010000", engine.told.first())
        assertTrue("${engine.told}", engine.told.last().removePrefix("seek ").toLong() in 1_011_000L..1_040_000L)
    }

    /** Two fingers that go from one distance to another, as parts of the screen's height. */
    private fun pinch(from: Float, to: Float) {
        rule.onAllNodes(isRoot()).onFirst().performTouchInput {
            fun off(by: Float) = Offset(0f, height * by / 2)
            pinch(center - off(from), center - off(to), center + off(from), center + off(to), 400)
        }
        rule.waitForIdle()
    }

    @Test fun aPinchMakesThePictureLargerAndBackAgain() {
        assertEquals(1f, engine.larger, 0f)
        pinch(0.2f, 0.36f)
        assertTrue("${engine.larger}", engine.larger in 1.3f..2f)
        assertTrue("it says so", there("${(engine.larger * 100).roundToInt()}%"))
        pinch(0.5f, 0.1f)
        assertEquals(1f, engine.larger, 0f)
        assertTrue("it is no swipe: ${engine.told}", engine.told.isEmpty())
        assertEquals(-1f, brightness, 0f)
    }

    @Test fun aFingerHeldOnOneSideChangesTheChapter() {
        fun hold(x: Float) = rule.onAllNodes(isRoot()).onFirst().performTouchInput {
            down(Offset(width * x, height * 0.5f))
            advanceEventTime(1_000)
            up()
        }
        hold(0.85f)
        rule.waitUntil(5_000) { there("Three") }
        assertEquals(listOf("seek 2000000"), engine.told)
        assertFalse("it is no tap", there("Pause") || there("Play"))
        engine.told.clear()
        // In the middle it does nothing.
        hold(0.5f)
        rule.waitForIdle()
        assertTrue(engine.told.isEmpty())
    }

    @Test fun aChapterIsChosenFromTheList() {
        swipe(Offset(0.5f, 0.3f), Offset(0.5f, 0.3f), 20)
        rule.waitUntil(5_000) { there("Chapters: Two") }
        tap("Chapters: Two")
        rule.waitUntil(5_000) { there("Three") }
        tap("Three")
        rule.waitUntil(5_000) { engine.told == listOf("seek 2000000") }
    }

    @Test fun aTapBesideTheMenuOnlyClosesIt() {
        swipe(Offset(0.5f, 0.3f), Offset(0.5f, 0.3f), 20)
        rule.waitUntil(5_000) { there("Sound and subtitles") }
        tap("Sound and subtitles")
        rule.waitUntil(5_000) { there("English text") && !there("Dutch") }
        tap("Sound")
        rule.waitUntil(5_000) { there("Dutch") && !there("English text") }
        // The empty place beside the tabs is still the menu.
        val tab = rule.onAllNodes(hasText("Sound")).onFirst().fetchSemanticsNode().boundsInRoot
        rule.onAllNodes(isRoot()).onFirst().performTouchInput { click(Offset(tab.right + 40f * density, tab.center.y)) }
        rule.waitForIdle()
        assertTrue(there("Dutch"))
        // On the time bar, which stays in view.
        rule.onAllNodes(isRoot()).onFirst().performTouchInput { click(Offset(width * 0.1f, height - 30f * density)) }
        rule.waitUntil(5_000) { !there("Dutch") }
        assertTrue("${engine.told}", engine.told.isEmpty())
        tap("Sound and subtitles")
        rule.waitUntil("it is still at the sound", 5_000) { there("Dutch") }
    }

    @Test fun theLeftSideIsForBrightness() {
        swipe(Offset(0.25f, 0.8f), Offset(0.25f, 0.2f), 400)
        val bright = brightness
        swipe(Offset(0.25f, 0.2f), Offset(0.25f, 0.6f), 400)
        assertTrue("$bright, then $brightness", brightness in 0f..<bright)
        assertTrue(engine.told.isEmpty())
    }

    @Test fun theRightSideIsForVolume() {
        val sound = rule.activity.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        // On older TVs silence is "Do not disturb", which an app can't turn on. Only phones have the swipes.
        assumeFalse(sound.isVolumeFixed || rule.activity.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK))
        val before = sound.getStreamVolume(AudioManager.STREAM_MUSIC)
        try {
            swipe(Offset(0.75f, 0.1f), Offset(0.75f, 0.95f), 400)
            assertEquals(0, sound.getStreamVolume(AudioManager.STREAM_MUSIC))
            swipe(Offset(0.75f, 0.7f), Offset(0.75f, 0.3f), 400)
            assertTrue(sound.getStreamVolume(AudioManager.STREAM_MUSIC) in 1..<sound.getStreamMaxVolume(AudioManager.STREAM_MUSIC))
            assertEquals("the brightness is as it was", -1f, brightness, 0f)
            assertTrue(engine.told.isEmpty())
        } finally {
            sound.setStreamVolume(AudioManager.STREAM_MUSIC, before, 0)
        }
    }

    @Test fun nothingWorksWhileItIsLockedButUnlocking() {
        swipe(Offset(0.5f, 0.3f), Offset(0.5f, 0.3f), 20)
        rule.waitUntil(5_000) { there("Lock the screen") }
        tap("Lock the screen")
        rule.waitUntil(5_000) { there("Unlock") && !there("Lock the screen") }
        swipe(Offset(0.25f, 0.5f), Offset(0.75f, 0.5f), 300)
        swipe(Offset(0.25f, 0.8f), Offset(0.25f, 0.2f), 300)
        InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
        rule.waitForIdle()
        assertTrue(engine.told.isEmpty())
        assertEquals(-1f, brightness, 0f)
        assertFalse(model.closed)
        // The first tap may only show the button.
        tap("Unlock")
        if (!there("Lock the screen")) tap("Unlock")
        rule.waitUntil(5_000) { there("Lock the screen") && !there("Unlock") }
    }
}
