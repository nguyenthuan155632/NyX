package dev.nyx.android.design.gallery

import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxTheme

// The components as they stand on the design boards, for the previews of the editor and for the screenshot tests.

private const val NIGHT = 0x21

@Preview(name = "Light", widthDp = 392)
@Preview(name = "Dark", widthDp = 392, uiMode = NIGHT)
internal annotation class BoardPreview

/** The width of a column on the boards. */
internal val BoardColumn = 392.dp

@Composable
internal fun Board(content: @Composable ColumnScope.() -> Unit) = NyxTheme(isSystemInDarkTheme()) { BoardPart(content) }

/** Without the theme, which a test chooses. */
@Composable
internal fun BoardPart(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.width(BoardColumn).background(Nyx.colors.background),
    verticalArrangement = Arrangement.spacedBy(14.dp),
    content = content,
)
