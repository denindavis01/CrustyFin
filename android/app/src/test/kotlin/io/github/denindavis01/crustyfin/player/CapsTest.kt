package io.github.denindavis01.crustyfin.player

import android.media.MediaCodecInfo.CodecProfileLevel as Level
import io.github.denindavis01.crustyfin.core.VideoDecoder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CapsTest {
    private fun video(vararg decoders: Decoder) = deviceCaps(decoders.toList(), false).video

    @Test fun `formats get Jellyfin's names, depth, level and size`() {
        val found = video(
            Decoder("video/avc", levels = listOf(Level.AVCProfileHigh to Level.AVCLevel52), maxSide = 4096),
            Decoder("video/hevc", levels = listOf(Level.HEVCProfileMain10 to Level.HEVCHighTierLevel51), maxSide = 8192),
            Decoder("video/av01", levels = listOf(Level.AV1ProfileMain8 to Level.AV1Level51), maxSide = 4096),
        )
        assertEquals(
            listOf(
                VideoDecoder("h264", 8u, 52u, 4096u), VideoDecoder("hevc", 10u, 153u, 8192u), VideoDecoder("av1", 8u, 13u, 4096u),
            ),
            found,
        )
    }

    @Test fun `every level has its number`() {
        val h264 = mapOf(
            Level.AVCLevel1 to 10u, Level.AVCLevel1b to 9u, Level.AVCLevel3 to 30u, Level.AVCLevel4 to 40u, Level.AVCLevel41 to 41u,
            Level.AVCLevel5 to 50u, Level.AVCLevel62 to 62u,
        )
        h264.forEach { (level, number) ->
            assertEquals(number, video(Decoder("video/avc", levels = listOf(1 to level))).single().maxLevel)
        }
        val hevc = mapOf(
            Level.HEVCMainTierLevel1 to 30u, Level.HEVCHighTierLevel1 to 30u, Level.HEVCMainTierLevel4 to 120u,
            Level.HEVCMainTierLevel41 to 123u, Level.HEVCHighTierLevel5 to 150u, Level.HEVCMainTierLevel62 to 186u,
        )
        hevc.forEach { (level, number) ->
            assertEquals(number, video(Decoder("video/hevc", levels = listOf(1 to level))).single().maxLevel)
        }
    }

    @Test fun `the chip counts before the software decoder`() {
        val chip = Decoder("video/avc", levels = listOf(1 to Level.AVCLevel41), maxSide = 1920)
        val software = Decoder("video/avc", software = true, levels = listOf(1 to Level.AVCLevel52), maxSide = 4096)
        assertEquals(VideoDecoder("h264", 8u, 41u, 1920u), video(software, chip).single())
    }

    @Test fun `software alone is only for small pictures`() {
        assertEquals(1920u, video(Decoder("video/av01", software = true, maxSide = 8192)).single().maxSide)
        assertEquals(1920u, video(Decoder("video/av01", software = true)).single().maxSide)
        assertEquals(1280u, video(Decoder("video/av01", software = true, maxSide = 1280)).single().maxSide)
    }

    @Test fun `what a decoder doesn't say stays unknown`() {
        assertEquals(VideoDecoder("vp9", 8u, null, null), video(Decoder("video/x-vnd.on2.vp9")).single())
    }

    @Test fun `sound and Dolby Vision`() {
        val decoders = listOf(Decoder("audio/mp4a-latm"), Decoder("audio/mpeg-l2"), Decoder("audio/unknown"), Decoder("video/dolby-vision"))
        assertEquals(setOf("aac", "mp2"), deviceCaps(decoders, true).audio.toSet())
        // The app's own decoders count as well, but only for what Jellyfin has a name for.
        assertEquals(setOf("aac", "mp2", "eac3"), deviceCaps(decoders, true, setOf("audio/eac3", "audio/mpeg-L2", "audio/x")).audio.toSet())
        assertTrue(deviceCaps(decoders, true).dolbyVision)
        // The TV can't show it, or nothing decodes it.
        assertFalse(deviceCaps(decoders, false).dolbyVision)
        assertFalse(deviceCaps(decoders.dropLast(1), true).dolbyVision)
    }
}
