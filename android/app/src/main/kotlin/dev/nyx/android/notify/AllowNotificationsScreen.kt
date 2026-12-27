package dev.nyx.android.notify

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import dev.nyx.android.R
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.QuietButton

/** Says what the notifications are for, before Android asks. */
@Composable
fun AllowNotificationsScreen(onAllow: () -> Unit, onNotNow: () -> Unit) = Box(
    Modifier
        .fillMaxSize()
        .background(Nyx.colors.background)
        .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout)),
) {
    EmptyState(
        Glyphs.Bell,
        stringResource(R.string.notice_allow),
        stringResource(R.string.notice_allow_text),
    ) {
        NyxButton(stringResource(R.string.allow_notifications), onAllow, Modifier.fillMaxWidth())
        QuietButton(stringResource(R.string.not_now), onNotNow, Modifier.fillMaxWidth())
    }
}
