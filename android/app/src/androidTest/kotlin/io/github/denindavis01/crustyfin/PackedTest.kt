package io.github.denindavis01.crustyfin

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.text.CueGroup
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.test.platform.app.InstrumentationRegistry
import io.github.denindavis01.crustyfin.player.FileReaders
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** packed.mkv has subtitles packed with zlib (mkvmerge --compression 0:zlib), which Media3 itself gives up on. */
@OptIn(UnstableApi::class)
class PackedTest {
    @Test fun aFilmWithPackedSubtitlesPlaysAndShowsThem() {
        val test = InstrumentationRegistry.getInstrumentation()
        val over = CountDownLatch(1)
        val texts = mutableListOf<String>()
        var problem: PlaybackException? = null
        lateinit var player: ExoPlayer
        test.runOnMainSync {
            player = ExoPlayer.Builder(test.targetContext)
                .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(samples()), FileReaders())).build()
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_VIDEO, true).setPreferredTextLanguage("und").setSelectUndeterminedTextLanguage(true).build()
            player.addListener(object : Player.Listener {
                override fun onCues(cues: CueGroup) {
                    texts += cues.cues.map { it.text.toString() }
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
            player.setMediaItem(MediaItem.fromUri("asset:///packed.mkv"))
            player.prepare()
            player.play()
        }
        val ended = over.await(20, TimeUnit.SECONDS)
        test.runOnMainSync { player.release() }
        problem?.let { throw AssertionError("packed.mkv", it) }
        assertTrue("it ends", ended)
        assertEquals(listOf("Packed words", "More packed words"), texts)
    }
}
