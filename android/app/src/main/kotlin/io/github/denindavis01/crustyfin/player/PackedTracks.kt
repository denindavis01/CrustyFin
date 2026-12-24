package io.github.denindavis01.crustyfin.player

import androidx.annotation.OptIn
import androidx.media3.common.DataReader
import androidx.media3.common.ParserException
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.DefaultExtractorInput
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.mkv.MatroskaExtractor
import androidx.media3.extractor.text.SubtitleParser
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.util.zip.DataFormatException
import java.util.zip.Inflater

// Parts of an MKV file, by their numbers in its format.
private const val TRACK = 0xAE
private const val TRACK_NUMBER = 0xD7
private const val TRACK_KIND = 0x83
private const val COMPRESSION = 0x5034
private const val COMPRESSION_KIND = 0x4254
private const val BLOCK = 0xA1
private const val SIMPLE_BLOCK = 0xA3
private const val ZLIB = 0L
private const val SUBTITLES = 17L

/** No picture or line of text comes near this. */
private const val MOST = 32 * 1024 * 1024

/**
 * Also reads MKV files with tracks that are packed with zlib, as MKVToolNix does with picture subtitles unless it is told
 * not to. Media3 gives up on the whole file for one such track, even when it isn't shown.
 */
@OptIn(UnstableApi::class)
class PackedTracks(texts: SubtitleParser.Factory, flags: Int) : MatroskaExtractor(texts, flags) {
    /** The packed tracks by their numbers, and whether each has subtitles. */
    private val packed = mutableMapOf<Int, Boolean>()
    private var track = 0
    private var subtitles = false
    private var zlib = false

    /** Whether a block wasn't read to its end, as when the network breaks off. Reading goes on in the middle of it. */
    private var inside = false

    override fun seek(position: Long, timeUs: Long) {
        inside = false
        super.seek(position, timeUs)
    }

    override fun startMasterElement(id: Int, contentPosition: Long, contentSize: Long) {
        when (id) {
            TRACK -> { track = 0; subtitles = false; zlib = false }
            // What it is unless it says otherwise.
            COMPRESSION -> zlib = true
        }
        super.startMasterElement(id, contentPosition, contentSize)
    }

    override fun integerElement(id: Int, value: Long) {
        when (id) {
            TRACK_NUMBER -> track = value.toInt()
            TRACK_KIND -> subtitles = value == SUBTITLES
            COMPRESSION_KIND -> {
                zlib = value == ZLIB
                if (zlib) return
            }
        }
        super.integerElement(id, value)
    }

    override fun endMasterElement(id: Int) {
        super.endMasterElement(id)
        if (id == TRACK && zlib) packed[track] = subtitles
    }

    override fun binaryElement(id: Int, contentSize: Int, input: ExtractorInput) {
        val block = id == BLOCK || id == SIMPLE_BLOCK
        if (block && packed.isNotEmpty() && contentSize <= 0) throw broken("A block of $contentSize bytes")
        val number = if (packed.isEmpty() || !block || inside) null else input.nextTrack()
        if (number !in packed) {
            inside = block
            super.binaryElement(id, contentSize, input)
            inside = false
            return
        }
        val start = input.position
        val whole = if (contentSize > MOST) {
            input.skipFully(contentSize)
            null
        } else {
            unpackedBlock(ByteArray(contentSize).also { input.readFully(it, 0, contentSize) })
        }
        if (whole == null) {
            // A subtitle more or less doesn't matter to the film. Its picture and sound do.
            if (packed[number] == true) return
            throw ParserException.createForUnsupportedContainerFeature("Track $number is packed in a way that can't be read")
        }
        val bytes = whole.inputStream()
        try {
            super.binaryElement(id, whole.size, DefaultExtractorInput(DataReader(bytes::read), start, start + whole.size))
        } catch (_: EOFException) {
            // Otherwise it looks as if the network broke off, and is tried again.
            throw broken("A packed block ends too early")
        }
    }

    private fun broken(what: String) = ParserException.createForMalformedContainer(what, null)

    private fun ExtractorInput.nextTrack(): Int {
        val number = ByteArray(8)
        peekFully(number, 0, 1)
        peekFully(number, 1, number.numberLength() - 1)
        resetPeekPosition()
        return number.number()
    }
}

/** A block begins with its track's number. The zeros before the first bit say how many more bytes that takes. */
private fun ByteArray.numberLength() = (this[0].countLeadingZeroBits() + 1).coerceAtMost(8)

private fun ByteArray.number(): Int {
    val length = numberLength()
    return (1..<length).fold(this[0].toInt() and (0xFF shr length)) { all, i -> (all shl 8) or (this[i].toInt() and 0xFF) }
}

/** The [block] of a packed track as it would be without packing, or nothing if it can't be read. */
internal fun unpackedBlock(block: ByteArray): ByteArray? {
    // After the number come the time (2 bytes) and the flags.
    val head = block.numberLength() + 3
    if (block.size <= head) return null
    // Several frames in one block are packed one by one. Nobody does that with subtitles.
    if (block[head - 1].toInt() and 0x06 != 0) return null
    val part = ByteArray(16 * 1024)
    val whole = ByteArrayOutputStream(part.size).apply { write(block, 0, head) }
    val zip = Inflater()
    try {
        zip.setInput(block, head, block.size - head)
        while (!zip.finished()) {
            val size = zip.inflate(part)
            if (size == 0 || whole.size() + size > MOST) return null
            whole.write(part, 0, size)
        }
    } catch (_: DataFormatException) {
        return null
    } finally {
        zip.end()
    }
    return whole.toByteArray()
}
