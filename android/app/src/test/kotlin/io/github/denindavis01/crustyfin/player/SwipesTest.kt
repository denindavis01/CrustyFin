package io.github.denindavis01.crustyfin.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SwipesTest {
    @Test fun `a slow swipe is precise and a fast one goes far`() {
        val slow = swipeSeek(100f, 100f)
        val normal = swipeSeek(100f, 500f)
        val fast = swipeSeek(100f, 2_500f)
        assertTrue("$slow ms", slow in 7_000f..12_000f)
        assertTrue("$normal ms", normal in 15_000f..25_000f)
        assertTrue("$fast ms", fast in 100_000f..160_000f)
    }

    @Test fun `it goes back like it goes ahead, and has a top speed`() {
        assertEquals(-swipeSeek(50f, 900f), swipeSeek(-50f, -900f), 0.01f)
        assertEquals(swipeSeek(1f, 3_000f), swipeSeek(1f, 20_000f), 0.01f)
    }
}
