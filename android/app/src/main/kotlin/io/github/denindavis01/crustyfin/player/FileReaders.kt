package io.github.denindavis01.crustyfin.player

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.ExperimentalApi
import androidx.media3.common.util.UnstableApi
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.ExtractorsFactory
import androidx.media3.extractor.ForwardingExtractorOutput
import androidx.media3.extractor.ForwardingTrackOutput
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.mkv.MatroskaExtractor
import androidx.media3.extractor.text.DefaultSubtitleParserFactory
import androidx.media3.extractor.text.SubtitleParser
import androidx.media3.extractor.ts.TsExtractor

/**
 * Discs have Dolby Vision in two layers (profile 7), which phones and TVs don't decode, and Media3 then gives up.
 * The first layer is plain HDR10, and decoders skip the second.
 */
@OptIn(UnstableApi::class)
internal fun Format.firstLayer(): Format =
    if (sampleMimeType != MimeTypes.VIDEO_DOLBY_VISION || codecs?.startsWith("dvhe.07") != true) this
    else buildUpon().setSampleMimeType(MimeTypes.VIDEO_H265).setCodecs(null).build()

/** Media3's readers of files, with [PackedTracks] for MKV, [BluRay] for discs, and [firstLayer] for what they find. */
@OptIn(UnstableApi::class, ExperimentalApi::class)
class FileReaders : ExtractorsFactory {
    private val all = DefaultExtractorsFactory()

    // What Media3's own readers are made with.
    private var texts: SubtitleParser.Factory = DefaultSubtitleParserFactory()
    private var rawTexts = false
    private var hagc = true

    override fun createExtractors() = all.createExtractors().wrapped()
    override fun createExtractors(uri: Uri, headers: Map<String, List<String>>) = all.createExtractors(uri, headers).wrapped()

    // Kotlin's own way to pass calls on leaves out these, as they have a default. Without them no subtitle is read.
    override fun setSubtitleParserFactory(factory: SubtitleParser.Factory) = apply {
        all.setSubtitleParserFactory(factory)
        texts = factory
    }

    @Deprecated("Deprecated in Media3")
    @Suppress("DEPRECATION")
    override fun experimentalSetTextTrackTranscodingEnabled(enabled: Boolean) = apply {
        all.experimentalSetTextTrackTranscodingEnabled(enabled)
        rawTexts = !enabled
    }
    override fun experimentalSetCodecsToParseWithinGopSampleDependencies(codecs: Int) =
        apply { all.experimentalSetCodecsToParseWithinGopSampleDependencies(codecs) }
    override fun setParseHagcMetadata(parse: Boolean) = apply {
        all.setParseHagcMetadata(parse)
        hagc = parse
    }

    private fun Array<Extractor>.wrapped() = flatMap {
        when (it) {
            is MatroskaExtractor -> listOf(mkv())
            is TsExtractor -> listOf(BluRay(texts, rawTexts), it)
            else -> listOf(it)
        }
    }.map(::Reader).toTypedArray<Extractor>()

    private fun mkv() = PackedTracks(
        texts,
        (if (rawTexts) MatroskaExtractor.FLAG_EMIT_RAW_SUBTITLE_DATA else 0) or
            (if (hagc) 0 else MatroskaExtractor.FLAG_DISABLE_HAGC_METADATA),
    )

    private class Reader(private val file: Extractor) : Extractor {
        override fun sniff(input: ExtractorInput) = file.sniff(input)
        override fun init(output: ExtractorOutput) = file.init(object : ForwardingExtractorOutput(output) {
            override fun track(id: Int, type: Int) = object : ForwardingTrackOutput(super.track(id, type)) {
                override fun format(format: Format) = super.format(format.firstLayer())
            }
        })
        override fun read(input: ExtractorInput, seekPosition: PositionHolder) = file.read(input, seekPosition)
        override fun seek(position: Long, timeUs: Long) = file.seek(position, timeUs)
        override fun release() = file.release()
        override fun getUnderlyingImplementation(): Extractor = file.underlyingImplementation
    }
}
