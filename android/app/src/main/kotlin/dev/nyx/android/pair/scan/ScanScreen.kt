package dev.nyx.android.pair.scan

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.BackBar
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.ViewfinderColors
import dev.nyx.android.design.drawGlyph
import dev.nyx.android.pair.PairPaper

enum class CameraAccess {
    /** The system is asking the user, or is about to. */
    Asking,
    Granted,
    Denied,

    /** Allowed, but there is no camera or another app holds it. */
    Broken,
}

/** [viewfinder] is the camera picture, drawn only when the camera may be used. */
@Composable
fun ScanScreen(
    access: CameraAccess,
    onBack: () -> Unit,
    onTypeInstead: () -> Unit,
    onAllowCamera: () -> Unit,
    viewfinder: @Composable BoxScope.() -> Unit,
) = PairPaper { height ->
    val notice = access == CameraAccess.Denied || access == CameraAccess.Broken
    // The words of a notice and the button under them grow with the font, the picture of the camera does not.
    val roomy = height >= 520.dp * (if (notice) LocalDensity.current.fontScale.coerceAtLeast(1f) else 1f)
    Column((if (roomy) Modifier else Modifier.verticalScroll(rememberScrollState())).navigationBarsPadding()) {
        BackBar(onBack)
        Column(
            Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(stringResource(R.string.scan_title), Modifier.semantics { heading() }, style = NyxType.title)
            Text(stringResource(R.string.scan_text), style = NyxType.hint, color = Nyx.colors.muted)
        }
        Box(
            Modifier
                .then(if (roomy) Modifier.weight(1f) else if (notice) Modifier.heightIn(min = 300.dp) else Modifier.height(300.dp))
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .clip(RoundedCornerShape(28.dp))
                .background(ViewfinderColors.frame),
            contentAlignment = Alignment.Center,
        ) {
            when (access) {
                CameraAccess.Asking -> Unit
                CameraAccess.Granted -> {
                    viewfinder()
                    Corners()
                }
                CameraAccess.Denied -> CameraNotice(
                    stringResource(R.string.scan_camera_off),
                    stringResource(R.string.scan_camera_off_text),
                    onAllowCamera,
                )
                CameraAccess.Broken -> CameraNotice(
                    stringResource(R.string.scan_camera_broken),
                    stringResource(R.string.scan_camera_broken_text),
                )
            }
        }
        NyxButton(
            stringResource(R.string.scan_type_instead),
            onTypeInstead,
            Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 20.dp, bottom = 16.dp),
            ButtonLook.Tinted,
        )
    }
}

private val CornerMarks = Glyph(236f, 5f) {
    line(
        "M3 50 V25 A22 22 0 0 1 25 3 h25 M186 3 h25 a22 22 0 0 1 22 22 v25 " +
            "M233 186 v25 a22 22 0 0 1 -22 22 h-25 M50 233 H25 A22 22 0 0 1 3 211 v-25",
    )
}

@Composable
private fun Corners() {
    Canvas(
        Modifier
            .padding(24.dp)
            .sizeIn(maxWidth = 236.dp, maxHeight = 236.dp)
            .fillMaxHeight()
            .aspectRatio(1f, matchHeightConstraintsFirst = true),
    ) { drawGlyph(CornerMarks, ViewfinderColors.corners) }
}

@Composable
private fun CameraNotice(title: String, text: String, onAllow: (() -> Unit)? = null) {
    Column(
        Modifier.padding(horizontal = 32.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = NyxType.question, color = ViewfinderColors.ink, textAlign = TextAlign.Center)
        Text(text, style = NyxType.hint, color = ViewfinderColors.muted, textAlign = TextAlign.Center)
        if (onAllow != null) {
            NyxButton(stringResource(R.string.scan_allow_camera), onAllow, Modifier.padding(top = 8.dp), ButtonLook.OnViewfinder)
        }
    }
}
