package io.github.denindavis01.crustyfin

import android.content.Context
import android.content.ContextWrapper
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.TeeAudioProcessor
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.player.FileReaders
import io.github.denindavis01.crustyfin.player.asInFile
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.PI
import kotlin.math.cos
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The app's own decoders. Each sample has another tone on every speaker (ffmpeg's aevalsrc, 5.1):
 * front left, front right, centre, bass, left behind and right behind.
 */
private val Tones = listOf(400, 600, 800, 60, 1000, 1200)

/** The test's own files. Its context alone won't do, as it has no application. */
internal fun samples(): Context = InstrumentationRegistry.getInstrumentation().let { test ->
    object : ContextWrapper(test.targetContext) {
        override fun getApplicationContext() = this
        override fun getAssets() = test.context.assets
    }
}

@OptIn(UnstableApi::class)
class SoundTest {
    private val test = InstrumentationRegistry.getInstrumentation()

    private class Heard : TeeAudioProcessor.AudioBufferSink {
        var channels = 0
        var encoding = C.ENCODING_INVALID
        var decoder = ""
        var format: String? = null
        val sound = ByteArrayOutputStream()

        override fun flush(sampleRateHz: Int, channelCount: Int, encoding: Int) {
            channels = channelCount
            this.encoding = encoding
        }

        override fun handleBuffer(buffer: ByteBuffer) {
            val part = ByteArray(buffer.remaining())
            buffer.get(part)
            sound.write(part)
        }

        /** One speaker's sound, without the start, when some decoders are still silent. */
        fun speaker(n: Int): List<Double> {
            val all = ByteBuffer.wrap(sound.toByteArray()).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
            return (9_600 until all.limit() / channels).map { all.get(it * channels + n) / 32768.0 }
        }
    }

    private fun play(file: String, track: Int): Heard {
        val heard = Heard()
        val over = CountDownLatch(1)
        var problem: PlaybackException? = null
        lateinit var player: ExoPlayer
        test.runOnMainSync {
            val renderers = object : DefaultRenderersFactory(test.targetContext) {
                override fun buildAudioSink(
                    context: Context, enableFloatOutput: Boolean, enableAudioOutputPlaybackParams: Boolean,
                ): AudioSink =
                    DefaultAudioSink.Builder(context).setAudioProcessors(arrayOf(TeeAudioProcessor(heard))).build()
            }.setExtensionRendererMode(DefaultRenderersFactory.EXTENSION_RENDERER_MODE_PREFER)
            player = ExoPlayer.Builder(test.targetContext, renderers)
                .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(samples()), FileReaders())).build()
            // Nothing is on until the right one is known, so no other is heard.
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_VIDEO, true).setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true).build()
            player.addAnalyticsListener(object : AnalyticsListener {
                override fun onAudioDecoderInitialized(
                    time: AnalyticsListener.EventTime, decoderName: String, initializedTimestampMs: Long, initializationDurationMs: Long,
                ) {
                    heard.decoder = decoderName
                }
            })
            player.addListener(object : Player.Listener {
                override fun onTracksChanged(tracks: Tracks) {
                    val wanted = tracks.asInFile(C.TRACK_TYPE_AUDIO).getOrNull(track) ?: return
                    heard.format = wanted.getTrackFormat(0).sampleMimeType
                    if (wanted.isSelected) return player.play()
                    player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                        .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, false).addOverride(TrackSelectionOverride(wanted.mediaTrackGroup, 0)).build()
                }
                override fun onPlaybackStateChanged(playbackState: Int) {
                    if (playbackState == Player.STATE_ENDED) over.countDown()
                }
                override fun onPlayerError(error: PlaybackException) {
                    problem = error
                    over.countDown()
                }
            })
            player.volume = 0f
            player.setMediaItem(MediaItem.fromUri("asset:///$file"))
            player.prepare()
        }
        val ended = over.await(20, TimeUnit.SECONDS)
        test.runOnMainSync { player.release() }
        problem?.let { throw AssertionError(file, it) }
        assertTrue("$file ends", ended)
        return heard
    }

    /** How much of [tone] there is (Goertzel). */
    private fun List<Double>.strength(tone: Int): Double {
        val turn = 2 * cos(2 * PI * tone / 48_000)
        var before = 0.0
        var last = 0.0
        for (value in this) last = (value + turn * last - before).also { before = last }
        return before * before + last * last - turn * before * last
    }

    private fun check(name: String, file: String = "$name.mka", track: Int = 0, format: String? = null, decoder: String = "ffmpeg") {
        val heard = play(file, track)
        if (format != null) assertEquals("track $track", format, heard.format)
        assertTrue("$name was decoded by ${heard.decoder}", heard.decoder.startsWith(decoder))
        assertEquals(C.ENCODING_PCM_16BIT, heard.encoding)
        assertEquals("$name's speakers", 6, heard.channels)
        val loudest = Tones.indices.map { n -> heard.speaker(n).let { sound -> Tones.maxBy { sound.strength(it) } } }
        assertEquals("$name's tones", Tones, loudest)
        // A tone at 0.3 of the loudest possible has a mean square of 0.045.
        val loudness = heard.speaker(0).let { sound -> sound.sumOf { it * it } / sound.size }
        assertEquals("$name's loudness", 0.045, loudness, 0.02)
    }

    @Test fun ac3() = check("ac3")
    @Test fun eac3() = check("eac3")
    @Test fun dts() = check("dts")
    @Test fun trueHd() = check("truehd")

    // The same from a disc, see DiscTest, where the player has the tracks in another order. PCM needs no decoder.
    @Test fun discPcm() = check("disc PCM", "disc.m2ts", 0, MimeTypes.AUDIO_RAW, decoder = "")
    @Test fun discTrueHd() = check("disc TrueHD", "disc.m2ts", 1, MimeTypes.AUDIO_TRUEHD)
    @Test fun discDts() = check("disc DTS", "disc.m2ts", 3, MimeTypes.AUDIO_DTS)
    @Test fun discDolbyPlus() = check("disc Dolby Digital Plus", "disc.m2ts", 4, MimeTypes.AUDIO_E_AC3)
}
