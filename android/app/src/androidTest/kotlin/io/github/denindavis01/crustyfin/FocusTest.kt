package io.github.denindavis01.crustyfin

import android.os.SystemClock
import android.view.KeyEvent
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.ui.AppModel
import io.github.denindavis01.crustyfin.ui.Look
import io.github.denindavis01.crustyfin.ui.Main
import io.github.denindavis01.crustyfin.ui.Messages
import io.github.denindavis01.crustyfin.ui.Palette
import io.github.denindavis01.crustyfin.ui.StartColors
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The rules for using the app with a remote. */
@OptIn(ExperimentalTestApi::class)
class FocusTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()
    private val lasting = MainScope()
    private val core = FakeCore()
    private lateinit var app: AppModel
    private val played = mutableListOf<PlayOrder>()

    @Before fun start() {
        app = AppModel(AppCore(core, core.events, lasting))
        rule.setContent {
            // With touch, nothing has the focus.
            val input = LocalInputModeManager.current
            LaunchedEffect(Unit) { input.requestInputMode(InputMode.Keyboard) }
            Look(Palette(StartColors), isTv = true) {
                Box(Modifier.fillMaxSize()) {
                    val accounts by app.accounts.collectAsStateWithLifecycle()
                    accounts?.let { Main(app, it, onPlay = played::add) }
                    Messages(app.core)
                }
            }
        }
        focusIsOn("Details")
    }

    @After fun end() {
        lasting.cancel()
        Texts.inUse = emptyMap()
    }

    private fun press(key: Key, times: Int = 1) = repeat(times) {
        // A dialog has a root of its own, and is the last one.
        rule.onAllNodes(isRoot()).onLast().performKeyInput { pressKey(key) }
        rule.waitForIdle()
    }

    private fun back() {
        InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
        rule.waitForIdle()
    }

    private fun focused() = rule.onAllNodes(isFocused()).fetchSemanticsNodes().map { node ->
        (node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
            node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }).joinToString()
    }

    private fun focusIsOn(name: String) {
        val named: SemanticsMatcher = hasContentDescription(name, substring = true) or hasText(name)
        try {
            rule.waitUntil(5_000) { rule.onAllNodes(isFocused() and named).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: Throwable) {
            throw AssertionError("The focus should be on $name, but is on ${focused()}", e)
        }
    }

    private fun goTo(place: String, steps: Int) {
        back()
        focusIsOn("Home")
        press(if (steps < 0) Key.DirectionUp else Key.DirectionDown, kotlin.math.abs(steps))
        focusIsOn(place)
        press(Key.DirectionCenter)
    }

    @Test fun backReturnsToTheCardThatWasOpened() {
        press(Key.DirectionDown, 2)
        focusIsOn("Title m1,")
        press(Key.DirectionRight, 11)
        focusIsOn("Title m12,")
        press(Key.DirectionCenter)
        focusIsOn("Play")
        back()
        focusIsOn("Title m12,")
    }

    @Test fun someoneInTheCreditsOpensAndBackReturnsToTheirName() {
        press(Key.DirectionDown, 2)
        press(Key.DirectionCenter)
        focusIsOn("Play")
        press(Key.DirectionDown)
        focusIsOn("Dee Director")
        press(Key.DirectionCenter)
        focusIsOn("Title m1,")
        press(Key.DirectionRight)
        press(Key.DirectionCenter)
        focusIsOn("Play")
        back()
        focusIsOn("Title m2,")
        back()
        focusIsOn("Dee Director")
        press(Key.DirectionDown)
        focusIsOn("Ana Someone")
        press(Key.DirectionCenter)
        focusIsOn("Title m1,")
        back()
        focusIsOn("Ana Someone")
    }

    @Test fun anotherProfileStartsFromTheServersThatAreKnown() {
        goTo("Settings", 2)
        focusIsOn("tester")
        press(Key.DirectionDown)
        press(Key.DirectionCenter)
        focusIsOn("Server")
        press(Key.DirectionDown)
        focusIsOn("Another server")
        back()
        focusIsOn("Add a profile")
    }

    @Test fun anotherLanguageKeepsTheFocus() {
        rule.runOnIdle { app.loadLanguage() }
        goTo("Settings", 2)
        focusIsOn("tester")
        for (step in 1..30) if ("Language" !in focused().first().split(", ")) press(Key.DirectionDown)
        focusIsOn("Language")
        press(Key.DirectionCenter)
        focusIsOn("Same as this device")
        press(Key.DirectionDown, 2)
        focusIsOn("Français")
        press(Key.DirectionCenter)
        focusIsOn("Language")
        // Until its window is gone, the dialog still gets the keys.
        rule.waitUntil(5_000) { rule.activity.hasWindowFocus() }
        back()
        focusIsOn("Settings")
        press(Key.DirectionUp, 2)
        focusIsOn("Accueil")
    }

    @Test fun backGoesToTheStartOfTheRowAndThenTheMenu() {
        press(Key.DirectionDown, 2)
        press(Key.DirectionRight, 11)
        back()
        focusIsOn("Title m1,")
        back()
        focusIsOn("Home")
        press(Key.DirectionRight)
        focusIsOn("Title")
    }

    @Test fun rowsRememberHowFarTheyWereScrolled() {
        press(Key.DirectionDown, 2)
        press(Key.DirectionRight, 11)
        press(Key.DirectionUp)
        press(Key.DirectionDown)
        // The card below, rather than one from the start of the row.
        rule.onNode(isFocused() and hasContentDescription("Title m1,", substring = true)).assertDoesNotExist()
    }

    @Test fun theMenuButtonOpensTheCardMenuAndTheFocusComesBack() {
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        press(Key.Menu)
        focusIsOn("Resume")
        press(Key.DirectionDown, 2)
        focusIsOn("Mark as watched")
        press(Key.DirectionCenter)
        focusIsOn("Title m2,")
    }

    private fun removeSecond() {
        press(Key.DirectionDown)
        press(Key.DirectionRight)
        focusIsOn("Title m2,")
        press(Key.Menu)
        focusIsOn("Resume")
        press(Key.DirectionDown, 4)
        press(Key.DirectionCenter)
        focusIsOn("Undo")
    }

    @Test fun removingACardOffersUndoAndThenGoesToTheNextCard() {
        removeSecond()
        press(Key.DirectionUp)
        focusIsOn("Title m3,")
    }

    @Test fun undoBringsTheCardBack() {
        removeSecond()
        press(Key.DirectionCenter)
        focusIsOn("Title m3,")
        press(Key.DirectionLeft)
        focusIsOn("Title m2,")
    }

    @Test fun removingTheLastCardGoesToTheOneBefore() {
        press(Key.DirectionDown)
        press(Key.DirectionRight, 3)
        focusIsOn("Title m4,")
        rule.runOnIdle {
            core.watching.removeAt(3)
            core.change()
        }
        focusIsOn("Title m3,")
    }

    @Test fun aChangedRowDoesNotTakeTheFocusFromTheMenu() {
        press(Key.DirectionDown)
        back()
        focusIsOn("Home")
        rule.runOnIdle {
            core.watching.removeAt(0)
            core.change()
        }
        rule.waitUntil(5_000) { rule.onAllNodes(hasContentDescription("Title m1,", substring = true)).fetchSemanticsNodes().size < 2 }
        focusIsOn("Home")
    }

    @Test fun aLibraryKeepsTheFocusWhenItsLastTitleGoes() {
        // An upright phone has two side by side, and this needs three.
        assumeTrue(rule.activity.resources.configuration.screenWidthDp >= 600)
        rule.runOnIdle {
            repeat(17) { core.movies.removeAt(core.movies.lastIndex) }
            core.change()
        }
        goTo("Movies", 1)
        focusIsOn("Title m1,")
        press(Key.DirectionRight, 2)
        focusIsOn("Title m3,")
        rule.runOnIdle {
            core.movies.removeAt(2)
            core.change()
        }
        focusIsOn("Title m2,")
        // One before it goes, so it moves up a place.
        rule.runOnIdle {
            core.movies.removeAt(0)
            core.change()
        }
        focusIsOn("Title m2,")
    }

    private fun plays(vararg ids: String) = assertEquals(ids.toList(), played.map { it.item.itemId })

    @Test fun thePlayButtonStartsWhatHasTheFocus() {
        press(Key.MediaPlayPause)
        plays("m1")
        // "Next title" is still the banner.
        press(Key.DirectionRight)
        press(Key.MediaPlay)
        plays("m1", "m1")
        press(Key.DirectionDown)
        press(Key.DirectionRight, 2)
        focusIsOn("Title m3,")
        // However long it is held.
        rule.onAllNodes(isRoot()).onLast().performKeyInput {
            keyDown(Key.MediaPlay)
            advanceEventTime(3_000)
        }
        rule.waitForIdle()
        plays("m1", "m1")
        rule.onAllNodes(isRoot()).onLast().performKeyInput { keyUp(Key.MediaPlay) }
        rule.waitForIdle()
        plays("m1", "m1", "m3")
        focusIsOn("Title m3,")
    }

    @Test fun thePlayButtonPlaysATitlesPage() {
        press(Key.DirectionDown)
        press(Key.DirectionCenter)
        focusIsOn("Play")
        press(Key.DirectionRight)
        focusIsOn("Mark as watched")
        press(Key.MediaPlayPause)
        plays("m1")
        // The page's own order, which is refused once another profile is signed in.
        assertEquals(7uL, played.single().page)
        press(Key.DirectionDown)
        focusIsOn("Dee Director")
        press(Key.MediaPlayPause)
        plays("m1")
    }

    /** Whether a press of a real Play button is used by what has the focus. What isn't goes on to the system. */
    private fun usesPlay(): Boolean {
        val screen = rule.activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        val now = SystemClock.uptimeMillis()
        val used = listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).map { action ->
            rule.runOnUiThread { screen.dispatchKeyEvent(KeyEvent(now, now, action, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, 0)) }
        }
        rule.waitForIdle()
        assertEquals("all of a press or nothing", 1, used.distinct().size)
        return used.first()
    }

    @Test fun thePlayButtonIsLeftAloneWhereNothingPlays() {
        assertEquals(true, usesPlay())
        plays("m1")
        // The card's menu has its own Play.
        press(Key.DirectionDown)
        press(Key.Menu)
        focusIsOn("Resume")
        press(Key.MediaPlay)
        focusIsOn("Resume")
        back()
        focusIsOn("Title m1,")
        back()
        focusIsOn("Home")
        assertEquals("the side menu", false, usesPlay())
        press(Key.DirectionUp)
        press(Key.DirectionCenter)
        rule.waitUntil(5_000) { rule.onAllNodes(isFocused() and hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        assertEquals("a text field", false, usesPlay())
        back()
        focusIsOn("Search")
        press(Key.DirectionDown, 4)
        focusIsOn("Settings")
        press(Key.DirectionCenter)
        focusIsOn("tester")
        assertEquals("a setting", false, usesPlay())
        plays("m1")
    }

    @Test fun arrowsLeaveTheSearchField() {
        goTo("Search", -1)
        rule.waitUntil(5_000) { rule.onAllNodes(isFocused() and hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasSetTextAction()).performTextInput("title m2")
        rule.waitUntil(5_000) { rule.onAllNodes(hasContentDescription("Title m2,", substring = true)).fetchSemanticsNodes().isNotEmpty() }
        press(Key.DirectionDown)
        focusIsOn("Title m2,")
        press(Key.DirectionUp)
        rule.onNode(isFocused() and hasSetTextAction()).assertExists()
        press(Key.DirectionLeft)
        focusIsOn("Search")
    }
}
