package dev.nyx.android.design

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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import dev.nyx.android.R
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.launch

/**
 * A bottom sheet, in the colour of a card: fields on it are filled with the background. [dims] darkens what is
 * behind it. [content] gets a function that slides the sheet away and then does what it is given. When the app is left
 * meanwhile that is done at once: nothing moves there, and it would be done when the person comes back, whenever that is.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NyxSheet(
    onDismiss: () -> Unit,
    title: String? = null,
    dims: Boolean = true,
    /** Not when a list in it does. */
    scrolls: Boolean = true,
    content: @Composable ColumnScope.(close: (then: () -> Unit) -> Unit) -> Unit,
) {
    val colors = Nyx.colors
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    // Its buttons can still be tapped while it slides away.
    val leaving = remember { AtomicBoolean(false) }
    val rest = remember { AtomicReference<(() -> Unit)?>(null) }
    LifecycleStartEffect(rest) { onStopOrDispose { rest.getAndSet(null)?.invoke() } }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        sheetMaxWidth = 560.dp,
        shape = SheetShape,
        containerColor = colors.card,
        contentColor = colors.ink,
        scrimColor = if (dims) colors.scrim else Color.Transparent,
        dragHandle = { SheetHandle() },
    ) {
        SheetBody(scrolls) {
            if (title != null) Text(title, Modifier.semantics { heading() }, style = NyxType.sheetTitle)
            content { then ->
                if (leaving.compareAndSet(false, true)) {
                    rest.set {
                        onDismiss()
                        then()
                    }
                    scope.launch { sheet.hide() }.invokeOnCompletion { rest.getAndSet(null)?.invoke() }
                }
            }
        }
    }
}

@Composable
fun SheetBody(scrolls: Boolean = true, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .imePadding()
            .then(if (scrolls) Modifier.verticalScroll(rememberScrollState()) else Modifier)
            .padding(start = 20.dp, end = 20.dp, bottom = 20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        content = content,
    )
}

/** The handle of a sheet, with the room around it. A tap on it closes the sheet, and that is what a screen reader says. */
@Composable
fun SheetHandle() {
    val says = stringResource(R.string.sheet_handle)
    Box(
        Modifier
            .semantics { contentDescription = says }
            .padding(top = 12.dp, bottom = 18.dp)
            .size(36.dp, 4.dp)
            .background(Nyx.colors.muted.copy(alpha = 0.5f), CircleShape),
    )
}
