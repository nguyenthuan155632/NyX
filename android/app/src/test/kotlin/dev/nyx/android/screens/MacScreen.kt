package dev.nyx.android.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter

/** What the design draws in place of the camera picture: the screen of a Mac with the pairing code on it. */
@Composable
fun BoxScope.MacScreen() {
    val shape = RoundedCornerShape(16.dp)
    Box(
        Modifier
            .fillMaxSize()
            .padding(start = 34.dp, end = 34.dp, top = 88.dp, bottom = 118.dp)
            .background(Color(0xFF171411), shape)
            .border(6.dp, Color(0xFF4A433B), shape),
    )
    val code = QRCodeWriter().encode("NYX K7M4PQ", BarcodeFormat.QR_CODE, 0, 0, mapOf(EncodeHintType.MARGIN to 0))
    Canvas(
        Modifier.align(Alignment.Center).size(170.dp).background(Color(0xFFF1EADF), RoundedCornerShape(12.dp)),
    ) {
        val cell = size.width / (code.width + 4)
        for (y in 0 until code.height) for (x in 0 until code.width) {
            if (code[x, y]) drawRect(Color(0xFF171411), Offset((x + 2) * cell, (y + 2) * cell), Size(cell, cell))
        }
    }
}
