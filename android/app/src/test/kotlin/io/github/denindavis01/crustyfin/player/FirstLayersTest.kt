package io.github.denindavis01.crustyfin.player

import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class FirstLayersTest {
    private fun dolbyVision(codecs: String) = Format.Builder().setSampleMimeType(MimeTypes.VIDEO_DOLBY_VISION).setCodecs(codecs)
        .setWidth(3840).setHeight(2160).setInitializationData(listOf(byteArrayOf(1, 2))).build()

    @Test fun `of two layers only the first is played`() {
        val found = dolbyVision("dvhe.07.06").firstLayer()
        assertEquals(MimeTypes.VIDEO_H265, found.sampleMimeType)
        assertEquals(null, found.codecs)
        assertEquals(3840, found.width)
        assertEquals(1, found.initializationData.size)
    }

    @Test fun `anything else is left alone`() {
        // Media3 itself knows what is under profile 8, and there is nothing under profile 5.
        for (codecs in listOf("dvhe.08.06", "dvh1.05.06")) dolbyVision(codecs).let { assertSame(it, it.firstLayer()) }
        val plain = Format.Builder().setSampleMimeType(MimeTypes.VIDEO_H265).setCodecs("hvc1.2.4.L153").build()
        assertSame(plain, plain.firstLayer())
    }
}
