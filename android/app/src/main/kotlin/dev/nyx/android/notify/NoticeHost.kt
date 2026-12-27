package dev.nyx.android.notify

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.AppContainer
import dev.nyx.android.main.currentTime
import kotlinx.coroutines.launch

/**
 * What the notifications need of the app once a Mac is paired: the page that asks to allow them, the first time,
 * and the card of an answer under way over the [content].
 */
@Composable
fun NoticeHost(container: AppContainer, content: @Composable () -> Unit) {
    val board = container.notices
    val settings by container.settings.settings.collectAsStateWithLifecycle()
    val access = rememberNotificationAccess {
        container.settings.rememberAskedToNotify()
    }
    // Questions that came before Android allowed them are still waiting, also when that was in its settings.
    var allowed by remember { mutableStateOf(access.allowed) }
    LaunchedEffect(access.allowed) {
        if (access.allowed && !allowed) board.redraw(all = true)
        allowed = access.allowed
    }
    if (!access.allowed && !settings.askedToNotify) {
        return AllowNotificationsScreen(access.ask, onNotNow = container.settings::rememberAskedToNotify)
    }

    val card by board.card.collectAsStateWithLifecycle()
    Box(Modifier.fillMaxSize()) {
        content()
        card?.let { item ->
            NoticeCard(
                item,
                currentTime(item),
                Modifier
                    .align(Alignment.TopCenter)
                    .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout))
                    .padding(12.dp),
            ) { action ->
                when (action) {
                    is NoticeAction.SendAgain -> container.scope.launch {
                        board.answer(item.notice.pane, item.notice.questionKey, action.answer)
                    }
                    NoticeAction.CheckNow -> container.link.retry()
                    else -> {
                        board.dismissCard()
                        board.request.value = item.notice.target
                    }
                }
            }
        }
    }
}

/** Goes where a tapped notification points to. */
@Composable
fun FollowNotices(board: NoticeBoard, go: (OpenRequest) -> Unit) {
    val request by board.request.collectAsStateWithLifecycle()
    LaunchedEffect(request) {
        request?.let {
            board.request.value = null
            board.opened(it.pane)
            go(it)
        }
    }
}

/** The user has everything the Mac sent in view, so no notification says that there is more. */
@Composable
fun TellOpenNotes(board: NoticeBoard) = LifecycleResumeEffect(board) {
    board.notes.open = true
    onPauseOrDispose { board.notes.open = false }
}

/** Tells the notifications that the user is looking at [pane], so they say nothing about it. */
@Composable
fun TellOpenPane(board: NoticeBoard, pane: Long) = LifecycleResumeEffect(pane) {
    board.openPane.value = pane
    onPauseOrDispose { if (board.openPane.value == pane) board.openPane.value = null }
}
