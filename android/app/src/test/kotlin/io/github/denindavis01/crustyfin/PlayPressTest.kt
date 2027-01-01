package io.github.denindavis01.crustyfin

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import io.github.denindavis01.crustyfin.ui.PlayPress
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayPressTest {
    private val press = PlayPress()
    private var music = false
    private var played = 0

    private fun down(began: Long, held: Int = 0, key: Key = Key.MediaPlay) =
        press.handle(key, KeyEventType.KeyDown, began, held, calledOff = false, free = { !music }) { played++ }

    private fun up(began: Long, calledOff: Boolean = false, key: Key = Key.MediaPlay) =
        press.handle(key, KeyEventType.KeyUp, began, 0, calledOff, free = { !music }) { played++ }

    @Test fun `both buttons play, once for each press`() {
        listOf(Key.MediaPlay, Key.MediaPlayPause).forEachIndexed { i, key ->
            val began = 100L * i
            assertTrue(down(began, key = key))
            assertEquals("not before it is let go", i, played)
            assertTrue(up(began, key = key))
            assertEquals(i + 1, played)
        }
    }

    @Test fun `holding it does nothing more`() {
        down(1)
        repeat(50) { assertTrue(down(1, held = it + 1)) }
        up(1)
        assertEquals(1, played)
    }

    @Test fun `a press that began elsewhere is not used`() {
        assertFalse(down(1, held = 7))
        assertFalse(up(1))
        // This one was let go elsewhere, and the next began there.
        assertTrue(down(2))
        assertFalse(up(3))
        assertEquals(0, played)
    }

    @Test fun `a press the system calls off does nothing`() {
        down(1)
        assertTrue(up(1, calledOff = true))
        assertEquals(0, played)
    }

    @Test fun `while music plays the whole press is left to it`() {
        music = true
        assertFalse(down(1))
        // It stopped for this very press.
        music = false
        assertFalse(down(1, held = 1))
        assertFalse(up(1))
        assertEquals(0, played)
        down(2)
        up(2)
        assertEquals(1, played)
    }

    @Test fun `other buttons are left alone`() {
        for (key in listOf(Key.MediaPause, Key.MediaStop, Key.DirectionCenter, Key.Spacebar)) {
            assertFalse(down(1, key = key))
            assertFalse(up(1, key = key))
        }
        assertEquals(0, played)
    }
}
