package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.hardware.display.DisplayManager
import android.media.MediaCodecInfo
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.os.Build
import android.view.Display
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.decoder.ffmpeg.FfmpegLibrary
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.VideoDecoder

/** One decoder of this device for one format. */
class Decoder(
    val mime: String,
    /** It has no chip of its own, so big pictures are too much for it. */
    val software: Boolean = false,
    /** Profiles and levels in Android's numbers. */
    val levels: List<Pair<Int, Int>> = emptyList(),
    val maxSide: Int? = null,
)

/** Android's names for formats, and Jellyfin's. */
private val VideoNames = mapOf(
    "video/avc" to "h264", "video/hevc" to "hevc", "video/av01" to "av1", "video/x-vnd.on2.vp9" to "vp9",
    "video/x-vnd.on2.vp8" to "vp8", "video/mpeg2" to "mpeg2video", "video/mp4v-es" to "mpeg4", "video/wvc1" to "vc1",
)
private val AudioNames = mapOf(
    "audio/mp4a-latm" to "aac", "audio/mpeg" to "mp3", "audio/mpeg-L2" to "mp2", "audio/ac3" to "ac3", "audio/eac3" to "eac3",
    "audio/vnd.dts" to "dts", "audio/true-hd" to "truehd", "audio/flac" to "flac", "audio/opus" to "opus",
    "audio/vorbis" to "vorbis", "audio/alac" to "alac",
)
/** What android/ffmpeg decodes, as many phones have no decoder for it. */
private val OwnSounds = listOf("audio/ac3", "audio/eac3", "audio/vnd.dts", "audio/true-hd", "audio/alac")
private const val DOLBY_VISION = "video/dolby-vision"
private const val SOFTWARE_MAX_SIDE = 1920

/** Each level is one more bit in Android's numbers. HEVC's have two bits, for its two tiers. */
private val H264Levels = listOf(10, 9, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, 62)
private val HevcLevels = listOf(30, 60, 63, 90, 93, 120, 123, 150, 153, 156, 180, 183, 186)

private fun maxLevel(mime: String, levels: List<Int>): Int? {
    val bit = 31 - (levels.maxOrNull()?.takeIf { it > 0 } ?: return null).countLeadingZeroBits()
    return when (mime) {
        "video/avc" -> H264Levels.getOrElse(bit) { H264Levels.last() }
        "video/hevc" -> HevcLevels.getOrElse(bit / 2) { HevcLevels.last() }
        "video/av01" -> bit
        else -> null
    }
}

private val TenBit = mapOf(
    "video/avc" to setOf(CodecProfileLevel.AVCProfileHigh10),
    "video/hevc" to setOf(
        CodecProfileLevel.HEVCProfileMain10, CodecProfileLevel.HEVCProfileMain10HDR10, CodecProfileLevel.HEVCProfileMain10HDR10Plus,
    ),
    "video/av01" to setOf(
        CodecProfileLevel.AV1ProfileMain10, CodecProfileLevel.AV1ProfileMain10HDR10, CodecProfileLevel.AV1ProfileMain10HDR10Plus,
    ),
    "video/x-vnd.on2.vp9" to setOf(
        CodecProfileLevel.VP9Profile2, CodecProfileLevel.VP9Profile2HDR, CodecProfileLevel.VP9Profile2HDR10Plus,
    ),
)

/** What the server is told this device can play. The app itself decodes the sounds in [own]. */
fun deviceCaps(decoders: List<Decoder>, showsDolbyVision: Boolean, own: Set<String> = emptySet()): DeviceCaps {
    val video = VideoNames.mapNotNull { (mime, name) ->
        val able = decoders.filter { it.mime == mime }
        // The player takes the chip when there is one.
        val used = able.filterNot { it.software }.ifEmpty { able }.ifEmpty { return@mapNotNull null }
        val levels = used.flatMap { it.levels }
        val side = used.mapNotNull { it.maxSide }.maxOrNull()
        VideoDecoder(
            codec = name,
            bitDepth = if (levels.any { it.first in TenBit[mime].orEmpty() }) 10u else 8u,
            maxLevel = maxLevel(mime, levels.map { it.second })?.toUInt(),
            maxSide = (if (used.all { it.software }) minOf(side ?: SOFTWARE_MAX_SIDE, SOFTWARE_MAX_SIDE) else side)?.toUInt(),
        )
    }
    val sounds = AudioNames.filterKeys { mime -> mime in own || decoders.any { it.mime.equals(mime, ignoreCase = true) } }.values.toList()
    return DeviceCaps(video, sounds, showsDolbyVision && decoders.any { it.mime == DOLBY_VISION })
}

@OptIn(UnstableApi::class)
fun Context.deviceCaps(): DeviceCaps {
    val decoders = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filterNot { it.isEncoder }.flatMap { codec ->
        codec.supportedTypes.mapNotNull { type ->
            // Some devices list types they then know nothing about.
            val able = runCatching { codec.getCapabilitiesForType(type) }.getOrNull() ?: return@mapNotNull null
            val sides = able.videoCapabilities?.let { maxOf(it.supportedWidths.upper, it.supportedHeights.upper) }
            Decoder(type, codec.isSoftware(), able.profileLevels.map { it.profile to it.level }, sides)
        }
    }
    val display = getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)
    @Suppress("DEPRECATION") // Its replacement is only for Android 14 and later.
    val hdr = display?.hdrCapabilities?.supportedHdrTypes ?: intArrayOf()
    val own = OwnSounds.filterTo(mutableSetOf(), FfmpegLibrary::supportsFormat)
    return deviceCaps(decoders, Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION in hdr, own)
}

private fun MediaCodecInfo.isSoftware() =
    if (Build.VERSION.SDK_INT >= 29) isSoftwareOnly else name.startsWith("OMX.google.") || name.startsWith("c2.android.")
