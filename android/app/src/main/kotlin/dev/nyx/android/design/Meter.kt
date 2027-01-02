package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/** How much of something is used, from 0 to 1. The number stands beside it or over it: this one only draws it. */
@Composable
fun Meter(share: Float, modifier: Modifier = Modifier, color: Color = Nyx.colors.accent) =
    Box(modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(Nyx.colors.sunken)) {
        Box(Modifier.fillMaxWidth(share.coerceIn(0f, 1f)).fillMaxHeight().background(color, CircleShape))
    }
