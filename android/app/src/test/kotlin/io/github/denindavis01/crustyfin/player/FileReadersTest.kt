package io.github.denindavis01.crustyfin.player

import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import java.io.ByteArrayOutputStream
import java.util.zip.DeflaterOutputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class FileReadersTest {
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

    private fun zlib(data: ByteArray) = ByteArrayOutputStream().also { out -> DeflaterOutputStream(out).use { it.write(data) } }.toByteArray()

    @Test fun `packed blocks are unpacked behind their head`() {
        val text = ByteArray(100_000) { (it % 7).toByte() }
        // Track 3, and track 300 with its number in two bytes. Then the time and the flags.
        for (number in listOf(byteArrayOf(0x83.toByte()), byteArrayOf(0x41, 0x2C))) {
            val head = number + byteArrayOf(0x12, 0x34, 0x80.toByte())
            assertArrayEquals(head + text, unpackedBlock(head + zlib(text)))
        }
    }

    @Test fun `what can't be unpacked is left out`() {
        val head = byteArrayOf(0x83.toByte(), 0, 0, 0)
        val packed = zlib(ByteArray(500) { it.toByte() })
        assertNull(unpackedBlock(head))
        assertNull(unpackedBlock(head + byteArrayOf(1, 2, 3, 4)))
        assertNull("cut short", unpackedBlock(head + packed.copyOf(packed.size / 2)))
        assertNull("several in one", unpackedBlock(byteArrayOf(0x83.toByte(), 0, 0, 0x02) + packed))
    }
}
