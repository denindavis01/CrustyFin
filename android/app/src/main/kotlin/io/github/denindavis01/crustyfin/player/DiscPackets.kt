package io.github.denindavis01.crustyfin.player

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.ts.TsExtractor
import java.io.EOFException
import kotlin.math.abs

internal const val PACKET = 188

/** On a disc each packet has its time in front of it. */
private const val TIME = 4
internal const val LONG_PACKET = TIME + PACKET

/** Where [place] in a file of long packets would be if they were plain ones. */
internal fun plainPlace(place: Long) =
    if (place < 0) place else place / LONG_PACKET * PACKET + (place % LONG_PACKET - TIME).coerceAtLeast(0)

/** The other way round. */
internal fun longPlace(place: Long) = place / PACKET * LONG_PACKET + (place % PACKET).let { if (it == 0L) 0 else TIME + it }

/** A [file] of long packets as if they were plain ones. Everything follows from the place in the file, so it can break off anywhere. */
@OptIn(UnstableApi::class)
internal class PlainPackets(val file: ExtractorInput) : ExtractorInput {
    /** Moves what belongs to plain packets together, in [count] bytes that began at [place] in the file. Says how much that is. */
    private fun ByteArray.packed(offset: Int, count: Int, place: Long): Int {
        var from = offset
        var to = offset
        var inPacket = (place % LONG_PACKET).toInt()
        while (from < offset + count) {
            val times = inPacket < TIME
            val part = minOf((if (times) TIME else LONG_PACKET) - inPacket, offset + count - from)
            if (!times) {
                copyInto(this, to, from, from + part)
                to += part
            }
            from += part
            inPacket = (inPacket + part) % LONG_PACKET
        }
        return to - offset
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        while (length > 0) {
            val place = file.position
            val count = file.read(buffer, offset, length)
            if (count == C.RESULT_END_OF_INPUT) return count
            buffer.packed(offset, count, place).let { if (it > 0) return it }
        }
        return 0
    }

    override fun peek(target: ByteArray, offset: Int, length: Int): Int {
        while (length > 0) {
            val place = file.peekPosition
            val count = file.peek(target, offset, length)
            if (count == C.RESULT_END_OF_INPUT) return count
            target.packed(offset, count, place).let { if (it > 0) return it }
        }
        return 0
    }

    override fun peekFully(target: ByteArray, offset: Int, length: Int, allowEndOfInput: Boolean): Boolean {
        var done = 0
        while (done < length) {
            val count = peek(target, offset + done, length - done)
            if (count == C.RESULT_END_OF_INPUT) {
                if (allowEndOfInput && done == 0) return false
                throw EOFException()
            }
            done += count
        }
        return true
    }

    override fun readFully(target: ByteArray, offset: Int, length: Int, allowEndOfInput: Boolean): Boolean {
        resetPeekPosition()
        return peekFully(target, offset, length, allowEndOfInput) && skipFully(length, allowEndOfInput)
    }

    override fun skip(length: Int): Int {
        val before = position
        while (position < before + length) {
            if (file.skip((longPlace(before + length) - file.position).toInt()) == C.RESULT_END_OF_INPUT) return C.RESULT_END_OF_INPUT
            if (position > before) break
        }
        return (position - before).toInt()
    }

    override fun skipFully(length: Int, allowEndOfInput: Boolean) =
        file.skipFully((longPlace(position + length) - file.position).toInt(), allowEndOfInput)

    override fun advancePeekPosition(length: Int, allowEndOfInput: Boolean) =
        file.advancePeekPosition((longPlace(peekPosition + length) - file.peekPosition).toInt(), allowEndOfInput)

    override fun peekFully(target: ByteArray, offset: Int, length: Int) { peekFully(target, offset, length, false) }
    override fun readFully(target: ByteArray, offset: Int, length: Int) { readFully(target, offset, length, false) }
    override fun skipFully(length: Int) { skipFully(length, false) }
    override fun advancePeekPosition(length: Int) { advancePeekPosition(length, false) }

    override fun resetPeekPosition() = file.resetPeekPosition()
    override fun getPeekPosition() = plainPlace(file.peekPosition)
    override fun getPosition() = plainPlace(file.position)
    override fun getLength() = plainPlace(file.length)
    override fun <E : Throwable> setRetryPosition(position: Long, e: E) = file.setRetryPosition(longPlace(position), e)
}

/** The clock is in the file every tenth of a second, which is 1.8 MB apart at the most a disc can have. */
private const val CLOCK_SEARCH = 10_000 * PACKET

/** Seeking goes this far ahead of the time, as a picture may only be there after the next place to enter the video. */
private const val EARLY = 1_000_000L

/** This close is close enough. */
private const val CLOSE = 500_000L

/** What the clock says at a [place] of the file, since its start. */
private class Mark(val place: Long, val timeUs: Long)

/**
 * Finds places in a film by the clock in it, as there is no list of them. Media3's own search needs about twice as many
 * tries, reads 1.8 MB in each where this stops at the first mark, and must be told beforehand how far apart they are.
 */
@OptIn(UnstableApi::class)
internal class Clock {
    /** The clock is in the packets of one stream. */
    private var stream = -1
    private var startedAt = 0L
    private var first: Mark? = null
    private var last: Mark? = null
    private var measured = false
    private var search: Search? = null

    /** Known after the first [step]s, or never if the file says nothing. */
    val lengthUs get() = last?.timeUs ?: C.TIME_UNSET

    /** Where the search for a time would begin. */
    fun place(timeUs: Long) = search(timeUs)?.place ?: 0

    fun seek(timeUs: Long) {
        search = search(timeUs)
    }

    /** Looks at the file. Says where to read next, or nothing if [input] is at the right place. */
    fun step(input: ExtractorInput): Long? = if (measured) search?.let { look(input, it) } else measure(input)

    private fun search(timeUs: Long): Search? {
        val aim = minOf(timeUs - EARLY, last?.timeUs ?: return null)
        return if (aim <= 0) null else Search(first!!, last!!, aim)
    }

    private fun measure(input: ExtractorInput): Long? {
        val start = first ?: marks(input).firstOrNull()
        first = start
        val end = ((input.length - CLOCK_SEARCH) / PACKET * PACKET).coerceAtLeast(0)
        if (start != null && input.position != end) return end
        last = if (start == null) null else marks(input).last().takeIf { it.timeUs > 0 }
        measured = true
        return if (start == null) null else 0
    }

    private fun look(input: ExtractorInput, search: Search): Long {
        if (input.position != search.place) return search.place
        if (search.ends(marks(input).firstOrNull())) {
            this.search = null
            // Otherwise it would have to ask the server again.
            val ahead = search.place - input.position
            if (ahead in 1..CLOCK_SEARCH) input.skipFully(ahead.toInt())
        }
        return search.place
    }

    /** What the clock says from here on, as far as it makes sense to look. */
    private fun marks(input: ExtractorInput) = sequence {
        input.resetPeekPosition()
        val packets = ByteArray(64 * PACKET)
        var place = input.position
        val end = minOf(place + CLOCK_SEARCH, input.length)
        while (end - place >= PACKET) {
            val size = minOf(packets.size.toLong(), end - place).toInt()
            input.peekFully(packets, 0, size)
            for (at in 0..size - PACKET step PACKET) packets.clock(at)?.let { yield(Mark(place + at, it)) }
            place += size
        }
    }

    private fun ByteArray.clock(at: Int): Long? {
        fun byte(n: Int) = this[at + n].toInt() and 0xFF
        // There is only a clock with room for it before the content, and if that says so.
        if (byte(0) != TsExtractor.TS_SYNC_BYTE || byte(3) and 0x20 == 0 || byte(4) < 7 || byte(5) and 0x10 == 0) return null
        val stream = byte(1) and 0x1F shl 8 or byte(2)
        val ticks = (6..9).fold(0L) { all, n -> all shl 8 or byte(n).toLong() } shl 1 or (byte(10) shr 7).toLong()
        if (this@Clock.stream < 0) {
            this@Clock.stream = stream
            startedAt = ticks
        }
        // 90 a millisecond, in 33 bits. After that it begins again.
        return if (stream != this@Clock.stream) null else (ticks - startedAt and 0x1FFFFFFFF) * 100 / 9
    }
}

/** Looks for a time between two places. */
private class Search(private var before: Mark, private var after: Mark, private val timeUs: Long) {
    /** How often in a row it was too early, or below zero too late. */
    private var same = 0

    /** Where to look next, or where it is. */
    var place = guess()
        private set

    private fun guess(): Long {
        // As if every second took as much of the file.
        val part = (timeUs - before.timeUs).toDouble() / (after.timeUs - before.timeUs)
        // From the same side again and again it would only creep there, so each step is twice as long, up to the middle.
        fun further(part: Double) = minOf(part * (1 shl (abs(same) - 1).coerceIn(0, 20)), maxOf(part, 0.5))
        val pushed = if (same >= 0) further(part) else 1 - further(1 - part)
        return (before.place + ((after.place - before.place) * pushed).toLong()) / PACKET * PACKET
    }

    /** Whether the search ends with this first [mark] from [place] on. */
    fun ends(mark: Mark?): Boolean {
        if (mark != null && abs(mark.timeUs - timeUs) <= CLOSE) {
            place = mark.place
            return true
        }
        if (mark != null && mark.timeUs < timeUs) {
            before = mark
            same = same.coerceAtLeast(0) + 1
        } else {
            after = Mark(place, mark?.timeUs ?: after.timeUs)
            same = same.coerceAtMost(0) - 1
        }
        val next = guess()
        val nothingBetween = next <= before.place || next >= after.place
        place = if (nothingBetween) before.place else next
        return nothingBetween
    }
}
