package dev.nyx.android.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest

/** Tells the user what did not work, over whatever is on the screen and clear of the bar at its bottom. */
@Composable
fun ProblemBar(problems: Flow<String>) {
    val host = remember { SnackbarHostState() }
    LaunchedEffect(problems) { problems.collectLatest { host.showSnackbar(it) } }
    Box(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.BottomCenter) {
        SnackbarHost(host, Modifier.widthIn(max = 640.dp).padding(start = 16.dp, end = 16.dp, bottom = 88.dp)) {
            Snackbar(
                shape = RoundedCornerShape(16.dp),
                containerColor = Nyx.colors.ink,
                contentColor = Nyx.colors.background,
            ) { Text(it.visuals.message, style = NyxType.small, color = Nyx.colors.background) }
        }
    }
}
