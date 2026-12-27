package dev.nyx.android.screens

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Path
import android.graphics.drawable.AdaptiveIconDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.core.graphics.PathParser
import androidx.test.core.app.ApplicationProvider
import dev.nyx.android.R
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** The icon as launchers cut it, as a themed icon, and as the status bar shows it. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class LauncherIconScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val context = ApplicationProvider.getApplicationContext<Context>()

    /** 72 of the 108 are seen, through [mask] of 100 x 100. */
    private fun cut(mask: String, vararg layers: Drawable): Bitmap {
        val bitmap = Bitmap.createBitmap(SIDE, SIDE, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.save()
        canvas.scale(SIDE / 100f, SIDE / 100f)
        canvas.clipPath(PathParser.createPathFromPathData(mask) as Path)
        canvas.scale(100f / SIDE, 100f / SIDE)
        for (layer in layers) {
            layer.setBounds(-SIDE / 4, -SIDE / 4, SIDE * 5 / 4, SIDE * 5 / 4)
            layer.draw(canvas)
        }
        canvas.restore()
        return bitmap
    }

    @Test
    fun masks() {
        val icon = ContextCompat.getDrawable(context, R.mipmap.ic_launcher) as AdaptiveIconDrawable
        val themed = checkNotNull(icon.monochrome).mutate().apply { setTint(Color.parseColor("#3E4A2E")) }
        val ground = ColorDrawable(Color.parseColor("#DDE7C7"))
        val small = checkNotNull(ContextCompat.getDrawable(context, R.drawable.ic_notification)).mutate()
        small.setTint(if (theme == "dark") Color.WHITE else Color.BLACK)
        val status = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888)
        small.setBounds(0, 0, 48, 48)
        small.draw(Canvas(status))
        val shown = listOf(CIRCLE, SQUIRCLE, ROUNDED).map { cut(it, icon.background, icon.foreground) } + cut(CIRCLE, ground, themed)
        compose.show(theme == "dark") {
            Row(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                for (picture in shown) Image(picture.asImageBitmap(), null, Modifier.size(72.dp))
                Image(status.asImageBitmap(), null, Modifier.size(24.dp))
            }
        }
        compose.settle()
        capture("launcher-icon-$theme")
    }

    companion object {
        private const val SIDE = 288
        private const val CIRCLE = "M50 0 A50 50 0 0 1 50 100 A50 50 0 0 1 50 0 z"
        private const val SQUIRCLE = "M50 0 C10 0 0 10 0 50 C0 90 10 100 50 100 C90 100 100 90 100 50 C100 10 90 0 50 0 z"
        private const val ROUNDED = "M20 0 H80 A20 20 0 0 1 100 20 V80 A20 20 0 0 1 80 100 H20 A20 20 0 0 1 0 80 V20 A20 20 0 0 1 20 0 z"

        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
