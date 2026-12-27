package dev.nyx.android.pair.scan

import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class QrReaderTest {
    private val payload = "nyx://pair?host=macbook-pro&code=K7M4PQ"

    /** A camera frame, darker where [dark] says so, with rows padded to [stride]. */
    private fun frame(width: Int, height: Int, stride: Int, dark: (Int, Int) -> Boolean) =
        ByteArray(stride * height).also { bytes ->
            for (y in 0 until height) for (x in 0 until width) bytes[y * stride + x] = if (dark(x, y)) 30 else -40
        }

    @Test
    fun `reads a code in a padded frame, light or dark`() {
        val code = QRCodeWriter().encode(payload, BarcodeFormat.QR_CODE, 300, 300)
        fun isDark(x: Int, y: Int) = x in 170 until 470 && y in 90 until 390 && code[x - 170, y - 90]
        assertEquals(payload, QrReader().read(frame(640, 480, 704) { x, y -> isDark(x, y) }, 704, 640, 480))
        assertEquals(payload, QrReader().read(frame(640, 480, 640) { x, y -> !isDark(x, y) }, 640, 640, 480))
    }

    @Test
    fun `an empty frame holds nothing`() {
        assertNull(QrReader().read(frame(640, 480, 640) { _, _ -> false }, 640, 640, 480))
    }
}
