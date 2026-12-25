package io.github.denindavis01.crustyfin.player

import androidx.media3.common.DataReader
import androidx.media3.extractor.DefaultExtractorInput
import java.io.ByteArrayOutputStream
import kotlin.math.sin
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DiscPacketsTest {
    @Test fun `long packets are read as plain ones from any place and in any pieces`() {
        val packets = List(40) { packet -> ByteArray(192) { if (it < 4) -1 else ((packet * 188 + it - 4) % 127).toByte() } }
        val file = packets.reduce(ByteArray::plus)
        val plain = packets.map { it.drop(4) }.flatten().toByteArray()
        for (start in listOf(0, 1, 4, 5, 191, 192, 194, 5_000)) for (piece in listOf(1, 3, 188, 192, 1_000, 9_400)) {
            // The network gives as much as it likes.
            val bytes = file.inputStream(start, file.size)
            val network = DataReader { buffer, offset, length -> bytes.read(buffer, offset, minOf(length, 1 + piece * 7 % 500)) }
            val input = PlainPackets(DefaultExtractorInput(network, start.toLong(), file.size.toLong()))
            val from = input.position.toInt()
            assertEquals(plain.size.toLong(), input.length)
            val peeked = ByteArray(700)
            input.peekFully(peeked, 0, 300)
            input.advancePeekPosition(100)
            input.peekFully(peeked, 400, 300)
            val seen = plain.copyOfRange(from, from + 700).also { it.fill(0, 300, 400) }
            assertArrayEquals("peeked from $start", seen, peeked)
            input.resetPeekPosition()
            input.skipFully(200)
            assertEquals(from + 200L, input.position)
            val rest = ByteArrayOutputStream()
            val buffer = ByteArray(piece)
            while (true) {
                assertEquals(from + 200L + rest.size(), input.position)
                val count = input.read(buffer, 0, piece)
                if (count < 0) break
                rest.write(buffer, 0, count)
            }
            assertArrayEquals("from $start in pieces of $piece", plain.copyOfRange(from + 200, plain.size), rest.toByteArray())
        }
        for (place in 0L..2_000L) assertEquals(place, plainPlace(longPlace(place)))
    }

    /** A film of two hours and 70 GB. Its clock comes every 5,000 packets, and some parts take ten times as much as others. */
    private class Film(val clocks: Boolean = true) {
        val size = 370_000_000L * PACKET
        var read = 0L
        fun timeUs(place: Long) = (place.toDouble() / size).let { 7_200_000_000.0 * (it + 0.0125 * sin(40 * it) + 0.00027 * sin(1_500 * it)) }.toLong()

        private fun packet(n: Long) = ByteArray(PACKET).also {
            it[0] = 0x47
            it[1] = 0x10
            it[2] = if (n % 3 == 0L) 1 else 2
            if (!clocks || n % 5_000 != 0L) return@also
            // It began long before the film, and begins again during it.
            val ticks = 8_500_000_000 + timeUs(n * PACKET) * 9 / 100 and 0x1FFFFFFFF
            it[2] = 1
            it[3] = 0x20
            it[4] = 7
            it[5] = 0x10
            for (i in 0..3) it[6 + i] = (ticks shr 25 - 8 * i).toByte()
            it[10] = (ticks shl 7).toByte()
        }

        fun from(start: Long): DefaultExtractorInput {
            var place = start
            var packet = packet(place / PACKET)
            return DefaultExtractorInput({ buffer, offset, length ->
                val at = (place % PACKET).toInt()
                val count = minOf(length, PACKET - at)
                packet.copyInto(buffer, offset, at, at + count)
                place += count
                read += count
                if (place % PACKET == 0L) packet = packet(place / PACKET)
                count
            }, start, size)
        }

        /** Reads as the player does. Says where that ends, and how often it asked the server for another place. */
        fun follow(clock: Clock, from: Long): Pair<Long, Int> {
            var input = from(from)
            var asked = 0
            while (true) {
                val place = clock.step(input) ?: return input.position to asked
                if (place == input.position) continue
                input = from(place)
                asked++
            }
        }
    }

    @Test fun `any time in a big film is found fast`() {
        val film = Film()
        val clock = Clock()
        assertEquals("the end, and back to the start", 0L to 2, film.follow(clock, 0))
        assertEquals(film.timeUs(film.size) / 1e6, clock.lengthUs / 1e6, 1.0)
        val times = (0..7_190 step 90).map { it * 1_000_000L } + clock.lengthUs
        film.read = 0
        val asked = times.map { timeUs ->
            clock.seek(timeUs)
            val (place, asked) = film.follow(clock, clock.place(timeUs))
            val early = (timeUs - film.timeUs(place)) / 1e6
            assertTrue("$early s before ${timeUs / 1_000_000} s", early in 0.4..1.6 || timeUs == 0L && place == 0L)
            asked
        }
        assertTrue("$asked", asked.average() < 4 && asked.max() <= 8)
        assertTrue("${film.read / times.size} bytes each", film.read / times.size < 4_000_000)
    }

    @Test fun `a file without a clock can only be played`() {
        val clock = Clock()
        assertEquals(0L to 0, Film(clocks = false).follow(clock, 0))
        assertTrue(clock.lengthUs < 0)
        clock.seek(60_000_000)
        assertNull(clock.step(Film().from(0)))
    }
}
