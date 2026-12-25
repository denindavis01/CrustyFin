package io.github.denindavis01.crustyfin

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.DataReader
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.ParsableByteArray
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.DefaultExtractorInput
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.SeekMap
import androidx.media3.extractor.TrackOutput
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.player.FileReaders
import java.io.ByteArrayInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * disc.m2ts is half a second of a made Blu-ray (ffmpeg -f mpegts -mpegts_m2ts_mode 1): H.264 that can be entered at every
 * fourth picture, two picture subtitles, and SoundTest's tones as PCM, TrueHD, DTS and Dolby Digital Plus. As on many
 * discs, nothing but the video's parameters tells where it can be entered; ffmpeg's own marks were taken out.
 */
@OptIn(UnstableApi::class)
class DiscTest {
    private class Track : TrackOutput {
        var format: Format? = null
        val times = mutableListOf<Long>()
        val keys = mutableListOf<Boolean>()

        override fun format(format: Format) { this.format = format }
        override fun sampleData(input: DataReader, length: Int, allowEndOfInput: Boolean, sampleDataPart: Int) =
            input.read(ByteArray(length), 0, length)
        override fun sampleData(data: ParsableByteArray, length: Int, sampleDataPart: Int) = data.skipBytes(length)
        override fun sampleMetadata(timeUs: Long, flags: Int, size: Int, offset: Int, cryptoData: TrackOutput.CryptoData?) {
            times += timeUs
            keys += flags and C.BUFFER_FLAG_KEY_FRAME != 0
        }
    }

    private class Film(private val file: ByteArray) : ExtractorOutput {
        val tracks = linkedMapOf<Int, Track>()
        lateinit var places: SeekMap
        private val place = PositionHolder()
        private var input = from(0)
        private val reader = FileReaders().createExtractors().first { reader -> reader.sniff(from(0)) }.also { it.init(this) }

        private fun from(place: Long): DefaultExtractorInput {
            val rest = ByteArrayInputStream(file, place.toInt(), file.size)
            return DefaultExtractorInput({ buffer, offset, length -> rest.read(buffer, offset, length) }, place, file.size.toLong())
        }

        fun read() = apply {
            while (true) when (reader.read(input, place)) {
                Extractor.RESULT_SEEK -> input = from(place.position)
                Extractor.RESULT_END_OF_INPUT -> break
            }
        }

        fun seek(timeUs: Long) = apply {
            val start = places.getSeekPoints(timeUs).first.position
            input = from(start)
            reader.seek(start, timeUs)
            tracks.values.forEach { it.times.clear(); it.keys.clear() }
        }

        override fun track(id: Int, type: Int) = tracks.getOrPut(id, ::Track)
        override fun endTracks() {}
        override fun seekMap(seekMap: SeekMap) { places = seekMap }
    }

    private val disc = InstrumentationRegistry.getInstrumentation().context.assets.open("disc.m2ts").use { it.readBytes() }

    /** The same without the time in front of each packet, as some programs save it. */
    private val plain = disc.toList().chunked(192).flatMap { it.drop(4) }.toByteArray()

    @Test fun everyTrackIsFoundInTheOrderOfTheServer() {
        for (file in listOf(disc, plain)) {
            val tracks = Film(file).read().tracks.values.toList()
            assertEquals(
                listOf(
                    MimeTypes.VIDEO_H264, MimeTypes.AUDIO_RAW, MimeTypes.AUDIO_TRUEHD, MimeTypes.AUDIO_AC3, MimeTypes.AUDIO_DTS,
                    MimeTypes.AUDIO_E_AC3, MimeTypes.APPLICATION_MEDIA3_CUES,
                ),
                tracks.map { it.format?.sampleMimeType },
            )
            val sounds = tracks.subList(1, 6).map { it.format!! }
            assertEquals(listOf("en", "fr", "fr", "de", "ja"), sounds.map { it.language })
            assertEquals(List(5) { 6 to 48_000 }, sounds.map { it.channelCount to it.sampleRate })
            // Two pictures, and each goes again.
            assertEquals(4, tracks.last().times.size)
            for (track in tracks - tracks[3]) assertTrue("${track.format}: ${track.times}", track.times.last() in 300_000L..600_000L)
        }
    }

    @Test fun theVideoCanBeEnteredWhereItsParametersAre() {
        val video = Film(disc).read().tracks.values.first()
        assertEquals(12, video.keys.size)
        assertEquals("${video.keys}", 3, video.keys.count { it })
        assertTrue(video.keys.first())
    }

    @Test fun seekingLeadsToTheRightPlace() {
        for (file in listOf(disc, plain)) {
            val film = Film(file).read()
            assertTrue(film.places.isSeekable)
            assertEquals(500_000.0, film.places.durationUs.toDouble(), 100_000.0)
            val (video, sound) = film.seek(300_000).read().tracks.values.take(2)
            assertTrue("${sound.times}", sound.times.first() < 300_000)
            assertTrue("${video.times}", video.keys.first() && video.times.first() < 300_000)
        }
    }
}
