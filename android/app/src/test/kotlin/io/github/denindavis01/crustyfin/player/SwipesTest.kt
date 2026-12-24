package io.github.denindavis01.crustyfin.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SwipesTest {
    private val film = 2 * 3_600_000L

    @Test fun `a short swipe goes seconds and a long one through the whole film`() {
        val short = swipeSeek(0.05f, film)
        val half = swipeSeek(0.5f, film)
        val whole = swipeSeek(1f, film)
        assertTrue("$short ms", short in 1_000f..8_000f)
        assertTrue("$half ms", half in 15 * 60_000f..25 * 60_000f)
        assertTrue("$whole ms", whole >= film)
        assertTrue("a short video has shorter ways", swipeSeek(0.5f, 24 * 60_000L) < 5 * 60_000f)
    }

    @Test fun `it goes back like it goes ahead`() {
        assertEquals(-swipeSeek(0.3f, film), swipeSeek(-0.3f, film), 0.01f)
        assertEquals(0f, swipeSeek(0f, film), 0f)
    }

    @Test fun `a jump is written with its sign`() {
        assertEquals("+20 s", signed(20_000))
        assertEquals("−5 s", signed(-5_400))
        assertEquals("−1:30", signed(-90_000))
    }

    @Test fun `the bar has a part for each chapter`() {
        assertEquals(listOf(0f to 0.25f, 0.25f to 0.5f, 0.5f to 1f), barParts(listOf(0.0, 25.0, 50.0, 100.0), 100_000))
        assertEquals(listOf(0f to 1f), barParts(emptyList(), 100_000))
        assertEquals(listOf(0f to 1f), barParts(listOf(0.0, 25.0), 0))
    }
}
