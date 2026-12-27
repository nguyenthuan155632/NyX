package dev.nyx.android.pair

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.LowBelow
import dev.nyx.android.design.PlainKeyboard
import dev.nyx.android.design.WideFrom

/**
 * An [intro], [fields] to type in, and the actions at the bottom, above the keyboard when it is open. What is
 * typed here are codes and addresses, never words. A phone on its side has no room for all of it in one column,
 * and the fields would be out of sight, so there they stand beside the intro.
 */
@Composable
fun FormPage(
    top: @Composable () -> Unit,
    intro: @Composable ColumnScope.() -> Unit,
    actions: @Composable ColumnScope.() -> Unit,
    fields: @Composable ColumnScope.() -> Unit,
) = PairPaper(widest = PaperWidth * 2) {
    BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
        // Measured without the keyboard: opening it must not change the arrangement under the fingers.
        val sideBySide = maxWidth >= WideFrom && maxHeight < LowBelow
        val page = Modifier.fillMaxSize().navigationBarsPadding().imePadding()
        PlainKeyboard {
            if (sideBySide) {
                Row(page) {
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                        top()
                        Column(Modifier.padding(horizontal = 24.dp), content = intro)
                    }
                    Column(Modifier.weight(1f).fillMaxHeight()) {
                        Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                            Column(
                                Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
                                content = fields,
                            )
                        }
                        Actions(actions)
                    }
                }
            } else {
                Column(Modifier.widthIn(max = PaperWidth).then(page)) {
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                        top()
                        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp)) {
                            intro()
                            fields()
                        }
                    }
                    Actions(actions)
                }
            }
        }
    }
}
