package dev.nyx.android.voice

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import kotlinx.coroutines.launch

/**
 * A sheet in the colour of a card, as the terminal designs have it. [dims] darkens what is behind it. [content]
 * gets a function that slides the sheet away and then does what it is given.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CardSheet(
    onDismiss: () -> Unit,
    dims: Boolean = true,
    content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit,
) {
    val colors = Nyx.colors
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        sheetMaxWidth = 560.dp,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
        containerColor = colors.card,
        contentColor = colors.ink,
        scrimColor = when {
            !dims -> Color.Transparent
            colors.isDark -> Color.Black.copy(alpha = 0.55f)
            else -> Color(0x6B2B2622)
        },
        dragHandle = {
            Box(
                Modifier
                    .padding(top = 12.dp, bottom = 18.dp)
                    .size(36.dp, 4.dp)
                    .background(colors.muted.copy(alpha = 0.5f), CircleShape),
            )
        },
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(start = 20.dp, end = 20.dp, bottom = 4.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            content { then ->
                scope.launch { sheet.hide() }.invokeOnCompletion {
                    onDismiss()
                    then()
                }
            }
        }
    }
}
