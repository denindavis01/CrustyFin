package io.github.denindavis01.crustyfin.player

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.ParsableBitArray
import androidx.media3.common.util.ParsableByteArray
import androidx.media3.common.util.TimestampAdjuster
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.Ac3Util
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.ForwardingExtractorOutput
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.SeekMap
import androidx.media3.extractor.SeekPoint
import androidx.media3.extractor.TrackOutput
import androidx.media3.extractor.text.SubtitleParser
import androidx.media3.extractor.ts.Ac3Reader
import androidx.media3.extractor.ts.DefaultTsPayloadReaderFactory
import androidx.media3.extractor.ts.ElementaryStreamReader
import androidx.media3.extractor.ts.H264Reader
import androidx.media3.extractor.ts.PesReader
import androidx.media3.extractor.ts.SeiReader
import androidx.media3.extractor.ts.TsExtractor
import androidx.media3.extractor.ts.TsPayloadReader

/** How many packets are looked at to tell what a file is. The list of its streams is in one of the first. */
private const val FIRST_PACKETS = 50

/**
 * Raw Blu-ray files (.m2ts, and .ts made from them). Media3 reads neither their long packets nor the streams that only
 * discs have. It says no to every other file.
 */
@OptIn(UnstableApi::class)
class BluRay(private val texts: SubtitleParser.Factory, private val rawTexts: Boolean) : Extractor {
    private var long = false
    private var disc = false
    private lateinit var file: TsExtractor
    private lateinit var output: ExtractorOutput
    private val clock = Clock()
    private var told = false
    private var packets: Packets? = null

    override fun sniff(input: ExtractorInput): Boolean {
        val start = ByteArray(FIRST_PACKETS * LONG_PACKET)
        input.peekFully(start, 0, start.size)
        fun packets(size: Int) = (1..5).all { start[it * size - PACKET].toInt() == TsExtractor.TS_SYNC_BYTE }
        long = packets(LONG_PACKET)
        disc = (long || packets(PACKET)) && "\u0005\u0004HDMV" in String(start, Charsets.ISO_8859_1)
        return long || disc
    }

    override fun init(output: ExtractorOutput) {
        this.output = output
        file = TsExtractor(
            TsExtractor.MODE_SINGLE_PMT, if (rawTexts) TsExtractor.FLAG_EMIT_RAW_SUBTITLE_DATA else 0, texts, TimestampAdjuster(0),
            if (disc) DiscStreams() else DefaultTsPayloadReaderFactory(), TsExtractor.DEFAULT_TIMESTAMP_SEARCH_BYTES,
        )
        // It doesn't know that one can seek.
        file.init(object : ForwardingExtractorOutput(output) {
            override fun seekMap(seekMap: SeekMap) {}
        })
    }

    override fun read(input: ExtractorInput, seekPosition: PositionHolder): Int {
        val packets = packets?.takeIf { it.file === input } ?: Packets(input, if (long) PlainPackets(input) else input).also { packets = it }
        val place = clock.step(packets.plain)
        if (place != null) {
            if (place == packets.plain.position) return Extractor.RESULT_CONTINUE
            seekPosition.position = inFile(place)
            return Extractor.RESULT_SEEK
        }
        if (!told) output.seekMap(if (clock.lengthUs == C.TIME_UNSET) SeekMap.Unseekable(C.TIME_UNSET) else Places())
        told = true
        return file.read(packets, seekPosition)
    }

    override fun seek(position: Long, timeUs: Long) {
        clock.seek(timeUs)
        file.seek(position, timeUs)
    }

    override fun release() {}

    private fun inFile(place: Long) = if (long) longPlace(place) else place

    private inner class Places : SeekMap {
        override fun isSeekable() = true
        override fun getDurationUs() = clock.lengthUs
        override fun getSeekPoints(timeUs: Long) = SeekMap.SeekPoints(SeekPoint(timeUs, inFile(clock.place(timeUs))))
    }

    /** Media3 looks for the end and for places itself if it knows how long the file is. [Clock] does that better. */
    private class Packets(val file: ExtractorInput, val plain: ExtractorInput) : ExtractorInput by plain {
        override fun getLength() = C.LENGTH_UNSET.toLong()
    }
}

/** What the numbers of the streams mean on a disc. Elsewhere some of them mean something else. */
@OptIn(UnstableApi::class)
private class DiscStreams : TsPayloadReader.Factory {
    private val usual = DefaultTsPayloadReaderFactory()
    private var pictures = false

    override fun createInitialPayloadReaders() = usual.createInitialPayloadReaders()
    override fun createPayloadReader(streamType: Int, esInfo: TsPayloadReader.EsInfo): TsPayloadReader? = when (streamType) {
        TsExtractor.TS_STREAM_TYPE_H264 ->
            PesReader(Entries(H264Reader(SeiReader(emptyList(), MimeTypes.VIDEO_MP2T), false, false, MimeTypes.VIDEO_MP2T)))
        // The second one is what Dolby Vision adds to the first, see [firstLayer].
        TsExtractor.TS_STREAM_TYPE_H265 -> if (pictures) null else usual.createPayloadReader(streamType, esInfo).also { pictures = true }
        0xEA -> PesReader(Vc1(esInfo))
        0x80 -> PesReader(Pcm(esInfo))
        0x82, 0x85, 0x86, 0xA2 -> usual.createPayloadReader(TsExtractor.TS_STREAM_TYPE_DTS_HD, esInfo)
        0x83 -> PesReader(TrueHd(esInfo))
        0x84, 0xA1 -> PesReader(DolbyPlus(esInfo))
        0x90 -> PesReader(Pictures(esInfo))
        else -> usual.createPayloadReader(streamType, esInfo)
    }
}

/**
 * Tells Media3 at which pictures a film can be entered. Many discs have hardly any of the kind that it looks for itself,
 * but every place to enter begins with the parameters of the video.
 */
@OptIn(UnstableApi::class)
private class Entries(private val video: ElementaryStreamReader) : ElementaryStreamReader {
    private var timeUs = C.TIME_UNSET
    private var flags = 0
    private var fresh = false

    override fun packetStarted(pesTimeUs: Long, flags: Int) {
        timeUs = pesTimeUs
        this.flags = flags
        fresh = true
    }

    override fun consume(data: ParsableByteArray) {
        if (fresh) video.packetStarted(timeUs, if (data.hasParameters()) flags or TsPayloadReader.FLAG_RANDOM_ACCESS_INDICATOR else flags)
        fresh = false
        video.consume(data)
    }

    private fun ParsableByteArray.hasParameters() = (position..limit() - 4).any { data.startsPart(it) && data[it + 3].toInt() and 0x1F == 7 }

    override fun seek() {
        fresh = false
        video.seek()
    }

    override fun createTracks(extractorOutput: ExtractorOutput, idGenerator: TsPayloadReader.TrackIdGenerator) =
        video.createTracks(extractorOutput, idGenerator)
    override fun packetFinished() = video.packetFinished()
    override fun endOfInputReached() = video.endOfInputReached()
}

/** Video is in parts, and these bytes begin each. */
private fun ByteArray.startsPart(at: Int) = this[at].toInt() == 0 && this[at + 1].toInt() == 0 && this[at + 2].toInt() == 1

/** Discs have whole things in their (longer) packets, so these are collected first. */
@OptIn(UnstableApi::class)
private abstract class WholePackets(private val kind: Int, private val info: TsPayloadReader.EsInfo) : ElementaryStreamReader {
    protected lateinit var track: TrackOutput
        private set
    private lateinit var id: String
    private val packet = ParsableByteArray()
    private var timeUs = C.TIME_UNSET

    protected abstract fun read(packet: ParsableByteArray, timeUs: Long)

    protected fun format(mime: String): Format.Builder = Format.Builder().setId(id).setContainerMimeType(MimeTypes.VIDEO_MP2T)
        .setSampleMimeType(mime).setLanguage(info.language).setRoleFlags(info.roleFlags)

    protected fun sound(mime: String, channels: Int, rate: Int) = format(mime).setChannelCount(channels).setSampleRate(rate)

    /** The last [size] bytes of the track belong together. */
    protected fun sample(timeUs: Long, size: Int, key: Boolean = true) =
        track.sampleMetadata(timeUs, if (key) C.BUFFER_FLAG_KEY_FRAME else 0, size, 0, null)

    override fun createTracks(extractorOutput: ExtractorOutput, idGenerator: TsPayloadReader.TrackIdGenerator) {
        idGenerator.generateNewId()
        id = idGenerator.formatId
        track = extractorOutput.track(idGenerator.trackId, kind)
    }

    override fun seek() = packet.reset(0)

    override fun packetStarted(pesTimeUs: Long, flags: Int) {
        packet.reset(0)
        timeUs = pesTimeUs
    }

    override fun consume(data: ParsableByteArray) {
        val size = packet.limit()
        val more = data.bytesLeft()
        if (size + more > packet.capacity()) packet.ensureCapacity(2 * (size + more))
        packet.setLimit(size + more)
        data.readBytes(packet.data, size, more)
    }

    override fun packetFinished() {
        if (packet.limit() > 0 && timeUs != C.TIME_UNSET) read(packet, timeUs)
        packet.reset(0)
    }
}

/** VC-1, for which few devices have a decoder. */
@OptIn(UnstableApi::class)
private class Vc1(info: TsPayloadReader.EsInfo) : WholePackets(C.TRACK_TYPE_VIDEO, info) {
    private var parameters: ByteArray? = null

    override fun read(packet: ParsableByteArray, timeUs: Long) {
        val data = packet.data
        val size = packet.limit()
        val key = size > 9 && data.startsPart(0) && data[3].toInt() == 0x0F
        if (key) {
            val picture = (4..size - 4).find { data.startsPart(it) && data[it + 3].toInt() == 0x0D } ?: return
            val found = data.copyOf(picture)
            if (!found.contentEquals(parameters)) {
                // 12 bits each, as half of the size less one.
                fun side(bits: Int) = ((bits and 0xFFF) + 1) * 2
                packet.position = 6
                val sides = packet.readUnsignedInt24()
                track.format(format(MimeTypes.VIDEO_VC1).setWidth(side(sides shr 12)).setHeight(side(sides)).setInitializationData(listOf(found)).build())
                parameters = found
            }
        }
        if (parameters == null) return
        packet.position = 0
        track.sampleData(packet, size)
        sample(timeUs, size, key)
    }
}

/** Where Android has the speakers that a disc has in this order. */
private class Speakers(val count: Int, vararg val places: Int)

private val SpeakersOf = mapOf(
    1 to Speakers(1, 0),
    3 to Speakers(2, 0, 1),
    4 to Speakers(3, 0, 1, 2),
    // One behind. Android has that only together with all others.
    5 to Speakers(7, 0, 1, 6),
    6 to Speakers(7, 0, 1, 2, 6),
    7 to Speakers(4, 0, 1, 2, 3),
    8 to Speakers(5, 0, 1, 2, 3, 4),
    9 to Speakers(6, 0, 1, 2, 4, 5, 3),
    10 to Speakers(8, 0, 1, 2, 6, 4, 5, 7),
    11 to Speakers(8, 0, 1, 2, 6, 4, 5, 7, 3),
)
private val RateOf = mapOf(1 to 48_000, 4 to 96_000, 5 to 192_000)

/** Uncompressed sound, but for a disc's own order of speakers and of the bytes in each number. */
@OptIn(UnstableApi::class)
private class Pcm(info: TsPayloadReader.EsInfo) : WholePackets(C.TRACK_TYPE_AUDIO, info) {
    private val sound = ParsableByteArray()
    private var head = 0

    override fun read(packet: ParsableByteArray, timeUs: Long) {
        if (packet.limit() < 4) return
        // Its size.
        packet.skipBytes(2)
        val head = packet.readUnsignedShort()
        val speakers = SpeakersOf[head shr 12] ?: return
        val rate = RateOf[head shr 8 and 0xF] ?: return
        // 20 bits are filled up to 24.
        val bytes = when (head shr 6 and 3) { 0 -> return; 1 -> 2; else -> 3 }
        if (head != this.head) {
            val encoding = if (bytes == 2) C.ENCODING_PCM_16BIT else C.ENCODING_PCM_24BIT
            track.format(sound(MimeTypes.AUDIO_RAW, speakers.count, rate).setPcmEncoding(encoding).build())
            this.head = head
        }
        // The number of speakers is always even on the disc.
        val step = (speakers.places.size + 1) / 2 * 2 * bytes
        val times = packet.bytesLeft() / step
        val size = times * speakers.count * bytes
        sound.reset(size)
        val from = packet.data
        val to = sound.data
        to.fill(0, 0, size)
        repeat(times) { time ->
            speakers.places.forEachIndexed { i, place ->
                val at = 4 + time * step + i * bytes
                val out = (time * speakers.count + place) * bytes
                for (n in 0 until bytes) to[out + n] = from[at + bytes - 1 - n]
            }
        }
        if (size == 0) return
        track.sampleData(sound, size)
        sample(timeUs, size)
    }
}

/** How many speakers each bit stands for in Dolby TrueHD. */
private val TrueHdSpeakers = intArrayOf(2, 1, 1, 2, 2, 2, 2, 1, 1, 2, 2, 1, 1)

/** A second has this many units of TrueHD. */
private const val TRUE_HD_UNITS = 1_200

/** Dolby TrueHD, and in the same stream plain Dolby Digital for older devices. Those are two tracks, for the server too. */
@OptIn(UnstableApi::class)
private class TrueHd(private val info: TsPayloadReader.EsInfo) : WholePackets(C.TRACK_TYPE_AUDIO, info) {
    private val plain = Ac3Reader(info.language, info.roleFlags, MimeTypes.VIDEO_MP2T)

    /** What the sound is like, as it is in the stream. */
    private var kind = 0
    private var entered = false

    // Units are tiny, so some make one sample, as in Media3.
    private var units = 0
    private var size = 0
    private var startUs = 0L

    override fun createTracks(extractorOutput: ExtractorOutput, idGenerator: TsPayloadReader.TrackIdGenerator) {
        super.createTracks(extractorOutput, idGenerator)
        plain.createTracks(
            object : ForwardingExtractorOutput(extractorOutput) {
                // The player only starts when it knows what every track is, and there may be nothing in this one.
                override fun track(id: Int, type: Int) = super.track(id, type).also {
                    it.format(sound(MimeTypes.AUDIO_AC3, 6, 48_000).setId(idGenerator.formatId).build())
                }
            },
            idGenerator,
        )
    }

    override fun seek() {
        super.seek()
        plain.seek()
        entered = false
        units = 0
        size = 0
    }

    override fun read(packet: ParsableByteArray, timeUs: Long) {
        val data = packet.data
        if (packet.limit() > 6 && data[0].toInt() == 0x0B && data[1].toInt() == 0x77 && Ac3Util.parseAc3SyncframeSize(data) == packet.limit()) {
            plain.packetStarted(timeUs, TsPayloadReader.FLAG_DATA_ALIGNMENT_INDICATOR)
            plain.consume(packet)
            return
        }
        var unitUs = timeUs
        while (packet.bytesLeft() >= 12) {
            val at = packet.position
            val length = (packet.readUnsignedShort() and 0xFFF) * 2
            packet.skipBytes(2)
            if (packet.readInt() == 0xF8726FBA.toInt()) enter(packet.readInt())
            packet.position = at
            if (length < 12 || length > packet.bytesLeft()) return
            if (entered) {
                if (units == 0) startUs = unitUs
                track.sampleData(packet, length)
                size += length
                if (++units == Ac3Util.TRUEHD_RECHUNK_SAMPLE_COUNT) finish()
            } else {
                packet.skipBytes(length)
            }
            unitUs += C.MICROS_PER_SECOND / TRUE_HD_UNITS
        }
    }

    /** A decoder can only begin at some units. They say what the sound is like. */
    private fun enter(kind: Int) {
        entered = true
        if (kind == this.kind) return
        finish()
        this.kind = kind
        val rate = (if (kind ushr 31 == 1) 44_100 else 48_000) shl (kind ushr 28 and 7)
        // Eight speakers, or six if it has no more.
        val bits = (kind and 0x1FFF).let { if (it != 0) it else kind ushr 15 and 0x1F }
        val speakers = TrueHdSpeakers.indices.sumOf { if (bits shr it and 1 == 1) TrueHdSpeakers[it] else 0 }
        track.format(sound(MimeTypes.AUDIO_TRUEHD, speakers, rate).build())
    }

    private fun finish() {
        if (size > 0) sample(startUs, size)
        units = 0
        size = 0
    }

    override fun endOfInputReached() = finish()
}

/**
 * Dolby Digital Plus for more than six speakers is plain Dolby Digital on a disc, and after each frame another with what
 * it adds. Decoders take the two together.
 */
@OptIn(UnstableApi::class)
private class DolbyPlus(info: TsPayloadReader.EsInfo) : WholePackets(C.TRACK_TYPE_AUDIO, info) {
    private val bits = ParsableBitArray()
    private var frame: Ac3Util.SyncFrameInfo? = null
    private var adds = false
    private var size = 0
    private var startUs = 0L
    private var format: Format? = null

    override fun seek() {
        super.seek()
        size = 0
    }

    override fun read(packet: ParsableByteArray, timeUs: Long) {
        var frameUs = timeUs
        while (packet.bytesLeft() > 6) {
            val at = packet.position
            if (packet.readUnsignedShort() != 0x0B77) return
            packet.position = at
            bits.reset(packet.data, packet.limit())
            bits.position = at * 8
            val found = Ac3Util.parseAc3SyncframeInfo(bits)
            if (found.frameSize !in 1..packet.bytesLeft()) return
            if (found.streamType != Ac3Util.SyncFrameInfo.STREAM_TYPE_TYPE1) {
                finish()
                frame = found
                startUs = frameUs
                frameUs += found.sampleCount * C.MICROS_PER_SECOND / found.sampleRate
            } else if (size == 0) {
                // There is nothing to add it to.
                packet.skipBytes(found.frameSize)
                continue
            } else {
                adds = true
            }
            track.sampleData(packet, found.frameSize)
            size += found.frameSize
        }
    }

    private fun finish() {
        val frame = frame
        if (size == 0 || frame == null) return
        val mime = frame.mimeType.takeUnless { adds } ?: MimeTypes.AUDIO_E_AC3
        val found = sound(mime, if (adds) 8 else frame.channelCount, frame.sampleRate).build()
        if (found != format) track.format(found)
        format = found
        sample(startUs, size)
        size = 0
    }

    override fun endOfInputReached() = finish()
}

private const val PICTURE_BEGINS = 0x16
private const val PICTURE_ENDS = 0x80

/** Picture subtitles (PGS). Each comes in several packets. */
@OptIn(UnstableApi::class)
private class Pictures(info: TsPayloadReader.EsInfo) : WholePackets(C.TRACK_TYPE_TEXT, info) {
    private var begun = false
    private var size = 0
    private var startUs = 0L

    override fun createTracks(extractorOutput: ExtractorOutput, idGenerator: TsPayloadReader.TrackIdGenerator) {
        super.createTracks(extractorOutput, idGenerator)
        track.format(format(MimeTypes.APPLICATION_PGS).build())
    }

    override fun seek() {
        super.seek()
        begun = false
    }

    override fun read(packet: ParsableByteArray, timeUs: Long) {
        while (packet.bytesLeft() >= 3) {
            val part = packet.readUnsignedByte()
            val length = 3 + packet.readUnsignedShort()
            packet.position -= 3
            if (length > packet.bytesLeft()) {
                begun = false
                return
            }
            if (part == PICTURE_BEGINS) {
                begun = true
                size = 0
                startUs = timeUs
            }
            if (!begun) {
                packet.skipBytes(length)
                continue
            }
            track.sampleData(packet, length)
            size += length
            if (part == PICTURE_ENDS) {
                sample(startUs, size)
                begun = false
            }
        }
    }
}
