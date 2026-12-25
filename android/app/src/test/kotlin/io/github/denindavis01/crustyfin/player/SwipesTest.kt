package io.github.denindavis01.crustyfin.player

import kotlin.math.abs
import kotlin.math.sign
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

    /** Goes to each of these parts of a screen 900 dp wide, always at the same [speed] in dp per second, 8 ms at a time. */
    private fun SeekWay.go(vararg to: Float, speed: Float, from: Float = 0f): Float {
        var at = from
        var way = 0f
        for (end in to) {
            val step = speed * 0.008f / 900 * (end - at).sign
            while (at != end) {
                val next = if (abs(end - at) <= abs(step)) end else at + step
                way = to(next, (next - at) * 900, 8)
                at = next
            }
        }
        return way
    }

    /** The finger stays where it is. Until then it still counts as quick for a moment. */
    private fun SeekWay.rest(at: Float) = repeat(20) { to(at, 0f, 16) }

    private fun swipe() = SeekWay(film / 2, film)

    @Test fun `a slow swipe only counts its way`() {
        assertEquals(swipeSeek(0.3f, film), swipe().go(0.3f, speed = 350f), 1f)
        assertEquals(swipeSeek(0.1f, film), swipe().go(0.3f, 0.1f, speed = 350f), 1f)
    }

    @Test fun `the faster it is, the further it goes`() {
        val slow = swipeSeek(0.3f, film)
        val ways = listOf(350f, 700f, 1_200f, 2_000f).map { swipe().go(0.3f, speed = it) }
        assertEquals(ways.sorted().distinct(), ways)
        assertTrue("$ways", ways.last() in 4 * slow..6 * slow)
        assertEquals(-ways.last(), swipe().go(-0.3f, speed = 2_000f), 1f)
    }

    @Test fun `a fast swipe is taken back by going back`() {
        for (speed in listOf(200f, 3_000f)) {
            val swipe = swipe()
            val far = swipe.go(0.3f, speed = 2_500f)
            val half = swipe.go(0.15f, speed = speed, from = 0.3f)
            assertTrue("$half of $far", half in 0.1f * far..0.6f * far)
            assertEquals(0f, swipe.go(0f, speed = speed, from = 0.15f), 0f)
            swipe.rest(0f)
            assertEquals("then a slow one is slow again", swipeSeek(-0.2f, film), swipe.go(-0.2f, speed = 200f), 1f)
        }
    }

    @Test fun `after a fast swipe a slow finger finds the same place again`() {
        val swipe = swipe()
        val far = swipe.go(0.3f, speed = 2_500f)
        swipe.rest(0.3f)
        assertEquals(far, swipe.go(0.25f, 0.32f, 0.3f, speed = 200f, from = 0.3f), 1f)
    }

    @Test fun `to and fro doesn't add up`() {
        val way = swipe().go(0.2f, 0.1f, 0.2f, 0.1f, 0.2f, 0.1f, 0.2f, 0.1f, 0.2f, speed = 2_500f)
        assertTrue("$way", way <= 6.01f * swipeSeek(0.2f, film))
    }

    @Test fun `at the end of the video the way back begins at once`() {
        val swipe = SeekWay(film - 600_000, film)
        assertEquals(600_000f, swipe.go(0.35f, speed = 2_500f), 1f)
        assertTrue(swipe.go(0.33f, speed = 200f, from = 0.35f) < 570_000f)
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
