package io.github.denindavis01.crustyfin

import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.PlayCue
import io.github.denindavis01.crustyfin.core.PlayMoment
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.PlayerModel
import io.github.denindavis01.crustyfin.player.PlayerScreen
import io.github.denindavis01.crustyfin.player.Trouble
import io.github.denindavis01.crustyfin.ui.Look
import io.github.denindavis01.crustyfin.ui.Palette
import io.github.denindavis01.crustyfin.ui.StartColors
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The rules for the player with a remote. */
@OptIn(ExperimentalTestApi::class)
class PlayerTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()
    private val lasting = MainScope()
    private val fake = FakeCore()
    private val engine = FakeEngine()
    private val playback = FakePlayback().apply { after = FakePlayback("b") }
    private lateinit var model: PlayerModel

    @Before fun start() {
        fake.playback = playback
        val core = AppCore(fake, fake.events, lasting)
        rule.runOnUiThread {
            model = PlayerModel(core, engine, PlayOrder(key("a")), { DeviceCaps(emptyList(), emptyList(), false) })
        }
        lateinit var input: InputModeManager
        rule.setContent {
            input = LocalInputModeManager.current
            LaunchedEffect(Unit) { input.requestInputMode(InputMode.Keyboard) }
            Look(Palette(StartColors), isTv = true) { PlayerScreen(model, core) }
        }
        rule.waitUntil(5_000) { engine.stream != null }
        rule.runOnUiThread {
            engine.position = 20_000
            engine.loaded()
        }
        rule.waitUntil(5_000) { model.next != null }
        engine.told.clear()
        // A key pressed while it changes can get lost.
        rule.waitUntil(5_000) { input.inputMode == InputMode.Keyboard }
        rule.waitUntil(5_000) { rule.onAllNodes(isFocused()).fetchSemanticsNodes().isNotEmpty() }
    }

    @After fun end() {
        rule.runOnUiThread { model.close() }
        lasting.cancel()
    }

    private fun press(key: Key, times: Int = 1) = repeat(times) {
        rule.onAllNodes(isRoot()).onFirst().performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    private fun back() {
        InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
        rule.waitForIdle()
    }

    private fun focusIsOn(name: String) = try {
        rule.waitUntil(5_000) {
            rule.onAllNodes(isFocused() and (hasContentDescription(name) or hasText(name))).fetchSemanticsNodes().isNotEmpty()
        }
    } catch (e: Throwable) {
        fun named(which: SemanticsMatcher) = rule.onAllNodes(which).fetchSemanticsNodes().map { it.config.toString() }
        throw AssertionError("The focus should be on $name, but is on ${named(isFocused())}. It is there: ${named(hasText(name))}", e)
    }

    // An emulator can take longer than the test's own clock says.
    private fun gone(name: String) = rule.waitUntil("$name is gone", 15_000) {
        rule.onAllNodes(hasContentDescription(name) or hasText(name)).fetchSemanticsNodes().isEmpty()
    }

    private fun offer(cue: PlayCue) {
        playback.now = PlayMoment(cue, null, false)
    }

    @Test fun arrowsSeekWhileTheControlsAreHidden() {
        press(Key.DirectionRight, 2)
        rule.waitUntil(5_000) { engine.told.isNotEmpty() }
        assertEquals(listOf("seek 40000"), engine.told)
        press(Key.DirectionLeft)
        rule.waitUntil(5_000) { engine.told.size == 2 }
        assertEquals("seek 30000", engine.told.last())
        rule.onNode(hasContentDescription("Pause")).assertDoesNotExist()
    }

    @Test fun theMiddleButtonPausesAndShowsTheControls() {
        press(Key.DirectionCenter)
        focusIsOn("Play")
        assertTrue(model.paused)
        press(Key.DirectionCenter)
        focusIsOn("Pause")
        assertFalse(model.paused)
        gone("Pause")
        press(Key.DirectionRight)
        rule.waitUntil(5_000) { engine.told == listOf("seek 30000") }
    }

    @Test fun backHidesTheControlsBeforeItLeaves() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        assertFalse(model.paused)
        // They stay while the video is paused, so only the button can hide them.
        press(Key.DirectionCenter)
        focusIsOn("Play")
        back()
        gone("Play")
        assertFalse(model.closed)
        back()
        assertTrue(model.closed)
    }

    @Test fun theArrowsMoveBetweenTheControlsAndSeekOnTheBar() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        press(Key.DirectionRight)
        focusIsOn("Next episode")
        press(Key.DirectionRight)
        focusIsOn("Sound and subtitles")
        press(Key.DirectionUp)
        focusIsOn("Position")
        assertEquals(emptyList<String>(), engine.told)
        press(Key.DirectionRight)
        rule.waitUntil(5_000) { engine.told == listOf("seek 30000") }
        press(Key.DirectionDown)
        rule.onNode(isFocused() and hasContentDescription("Position")).assertDoesNotExist()
    }

    @Test fun tracksAreChosenInTheMenu() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        press(Key.DirectionRight, 2)
        press(Key.DirectionCenter)
        focusIsOn("Off")
        press(Key.DirectionDown)
        focusIsOn("English text")
        press(Key.DirectionCenter)
        rule.waitUntil(5_000) { engine.told == listOf("choose 1 3") }
        focusIsOn("Pause")
        press(Key.DirectionRight, 2)
        press(Key.DirectionCenter)
        focusIsOn("English text")
        press(Key.DirectionUp, 2)
        focusIsOn("Subtitles")
        press(Key.DirectionRight)
        press(Key.DirectionCenter)
        focusIsOn("Sound")
        press(Key.DirectionDown, 2)
        focusIsOn("Dutch")
        press(Key.DirectionCenter)
        rule.waitUntil(5_000) { engine.told == listOf("choose 1 3", "choose 2 3") }
        focusIsOn("Pause")
        assertFalse(model.paused)
    }

    @Test fun theArrowsStayInTheMenu() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        press(Key.DirectionRight, 2)
        press(Key.DirectionCenter)
        focusIsOn("Off")
        press(Key.DirectionLeft)
        press(Key.DirectionRight)
        press(Key.DirectionDown, 4)
        focusIsOn("Dutch text")
        press(Key.DirectionUp, 5)
        focusIsOn("Subtitles")
        assertEquals(emptyList<String>(), engine.told)
    }

    @Test fun backClosesTheMenuOnly() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        press(Key.DirectionRight, 2)
        press(Key.DirectionCenter)
        focusIsOn("Off")
        back()
        focusIsOn("Pause")
        assertFalse(model.closed)
    }

    @Test fun anIntroIsSkippedWithOnePress() {
        offer(PlayCue.Skip("Skip intro", 60.0, true))
        focusIsOn("Skip intro")
        press(Key.DirectionRight)
        rule.waitUntil(5_000) { engine.told == listOf("seek 30000") }
        press(Key.DirectionCenter)
        assertEquals("seek 60000", engine.told.last())
        assertFalse(model.paused)
    }

    @Test fun theNextEpisodeIsOfferedAndRefused() {
        offer(PlayCue.UpNext(9.0))
        focusIsOn("Next episode in 9 s")
        press(Key.DirectionRight)
        focusIsOn("Not now")
        assertEquals(emptyList<String>(), engine.told)
        press(Key.DirectionCenter)
        gone("Not now")
        assertEquals("stay", playback.told.last())
        press(Key.DirectionCenter)
        focusIsOn("Play")
    }

    @Test fun theNextEpisodeStarts() {
        offer(PlayCue.UpNext(null))
        focusIsOn("Next episode")
        press(Key.DirectionCenter)
        rule.waitUntil(5_000) { engine.stream?.url == "b/file" }
        gone("Next episode")
        rule.waitUntil(5_000) { playback.told.any { it.startsWith("stop") } }
    }

    @Test fun aProblemHasTheFocusOnWhatHelps() {
        press(Key.DirectionDown)
        focusIsOn("Pause")
        rule.runOnUiThread { model.onStopped(Trouble.CONNECTION) }
        focusIsOn("Try again")
        press(Key.DirectionRight)
        focusIsOn("Back")
        press(Key.DirectionLeft)
        press(Key.DirectionCenter)
        gone("Try again")
        assertEquals(listOf("retry"), engine.told)
    }
}
