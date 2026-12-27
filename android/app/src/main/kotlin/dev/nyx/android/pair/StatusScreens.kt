package dev.nyx.android.pair

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.NyxButton

@Composable
fun SearchingScreen(onCancel: () -> Unit) = MessagePage(
    onBack = onCancel,
    headline = "Looking for your Mac",
    message = "Keep NyX open on the Mac. This usually takes a few seconds.",
    picture = { DevicesPicture(Meeting.Searching) },
    actions = { NyxButton("Cancel", onCancel, Modifier.fillMaxWidth(), ButtonLook.Outlined) },
)

@Composable
fun PairedScreen(macName: String, onShowTabs: () -> Unit, onBack: () -> Unit) = MessagePage(
    onBack = onBack,
    headline = "Paired with $macName",
    message = "You can see its tabs and type into them. Only this phone can use this pairing.",
    picture = { DevicesPicture(Meeting.Met) },
    actions = { NyxButton("Show my tabs", onShowTabs, Modifier.fillMaxWidth()) },
)
