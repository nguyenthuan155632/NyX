package dev.nyx.android.look

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.WorkingDots
import dev.nyx.android.design.Banner
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.LowBelow
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Space
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.design.UnderBar
import dev.nyx.android.design.WideFrom
import dev.nyx.android.design.restsHere
import dev.nyx.android.link.LookAct
import dev.nyx.android.words.rememberWords

/** What the page about one target shows. [now] is in milliseconds. */
class LookView(
    val name: String,
    /** A web page: it can be tapped and typed into. Everything else is only to look at. */
    val isPage: Boolean,
    val state: LookState,
    val now: Long,
    val online: Boolean,
)

class LookActions(
    /** Null where it stands beside something else. */
    val back: (() -> Unit)? = null,
    /** To look at something else. */
    val pick: () -> Unit = {},
    val refresh: () -> Unit = {},
    val more: () -> Unit = {},
    val act: (LookAct) -> Unit = {},
    val resume: () -> Unit = {},
    /** A finger is on the screen. */
    val touched: () -> Unit = {},
    val reconnect: () -> Unit = {},
    val forgetNotDone: () -> Unit = {},
    val takeUntyped: () -> Unit = {},
)

/** One target with as much of the screen as there is. On a phone on its side what can be done stands beside it. */
@Composable
fun LookPage(view: LookView, bottom: Dp, actions: LookActions, modifier: Modifier = Modifier) = BoxWithConstraints(
    modifier.fillMaxSize().background(Nyx.colors.background).imePadding().noticing(actions.touched),
) {
    val low = maxHeight < LowBelow && maxWidth >= WideFrom
    // Over the keyboard there is no system bar to keep clear.
    val end = if (WindowInsets.ime.getBottom(LocalDensity.current) > 0) 0.dp else bottom
    // In a small pane of a split the picture needs the room more than the keys do, until somebody types.
    val small = maxHeight < LowBelow && WindowInsets.ime.getBottom(LocalDensity.current) == 0
    val line = rememberTypeLine()
    LaunchedEffect(view.state.untyped) {
        line.takeBack(view.state.untyped ?: return@LaunchedEffect)
        actions.takeUntyped()
    }
    val canAct = view.online && view.state.refused == null && !view.state.paused
    if (low) {
        var typing by rememberSaveable { mutableStateOf(false) }
        // Without the line nothing else takes the keys of who was typing as the phone was turned.
        Row(if (view.isPage && !typing) Modifier.restsHere(line.typing) else Modifier) {
            SideBar(view, canAct, typing, { typing = it }, actions)
            Column(Modifier.weight(1f)) {
                Box(Modifier.weight(1f)) {
                    Seen(view, end, actions)
                    if (view.state.picture != null) Caption(view, Modifier.align(Alignment.BottomEnd).padding(Space.s12))
                }
                if (view.isPage && typing) PageKeys(canAct, actions.act, line, Modifier.padding(bottom = end), ways = false)
            }
        }
    } else {
        Column {
            LookBar(view, actions)
            val under = view.isPage || view.state.picture != null && view.state.refused == null
            Box(Modifier.weight(1f)) { Seen(view, if (under) 0.dp else end, actions) }
            if (view.isPage) PageKeys(canAct, actions.act, line, Modifier.padding(bottom = end), keys = !small) else if (under) ViewOnly(end)
        }
    }
}

/** Calls [touched] for every finger that comes down, whatever it is for. */
private fun Modifier.noticing(touched: () -> Unit) = pointerInput(touched) {
    awaitPointerEventScope {
        while (true) if (awaitPointerEvent(PointerEventPass.Initial).type == PointerEventType.Press) touched()
    }
}

@Composable
private fun LookBar(view: LookView, actions: LookActions) = Row(
    Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 4.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    if (actions.back != null) GlyphButton(Glyphs.Back, stringResource(R.string.back), actions.back) else Spacer(Modifier.width(12.dp))
    Title(view, actions.pick, Modifier.weight(1f))
    RefreshButton(view.state.check == Check.Asking, actions.refresh)
    GlyphButton(Glyphs.More, stringResource(R.string.look_more), actions.more)
}

/** What is looked at, and how old the picture is. A tap leads to everything else there is. */
@Composable
private fun Title(view: LookView, onPick: () -> Unit, modifier: Modifier) = Column(
    modifier
        .clip(KeyShape)
        .clickable(role = Role.Button, onClickLabel = stringResource(R.string.look_pick), onClick = onPick)
        .padding(horizontal = 4.dp, vertical = 4.dp),
) {
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            view.name,
            Modifier.weight(1f, fill = false).semantics { heading() },
            style = NyxType.cardTitle,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        GlyphIcon(Glyphs.Down, 14.dp, Nyx.colors.muted)
    }
    Age(view)
}

@Composable
private fun Age(view: LookView) = Row(
    horizontalArrangement = Arrangement.spacedBy(6.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    // Heard only when somebody asked: a line that counts seconds would never be quiet.
    val said = if (view.state.check != null) Modifier.semantics { liveRegion = LiveRegionMode.Polite } else Modifier
    Text(view.state.line(view.now, rememberWords()), said, style = NyxType.small, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (view.state.loading && view.online || view.state.check == Check.Asking) WorkingDots(14.dp)
}

/** It turns while a picture is on its way. */
@Composable
private fun RefreshButton(turns: Boolean, onRefresh: () -> Unit) {
    val turn = remember { Animatable(0f) }
    LaunchedEffect(turns) {
        // The turn that has begun is finished.
        if (!turns && turn.value > 0f) turn.animateTo(FULL_TURN, tween(TURN_MS / 2))
        turn.snapTo(0f)
        while (turns) {
            turn.animateTo(FULL_TURN, tween(TURN_MS, easing = LinearEasing))
            turn.snapTo(0f)
        }
    }
    GlyphButton(Glyphs.Refresh, stringResource(R.string.look_refresh), onRefresh, Modifier.graphicsLayer { rotationZ = turn.value })
}

private const val FULL_TURN = 360f
private const val TURN_MS = 700

@Composable
private fun SideBar(view: LookView, canAct: Boolean, typing: Boolean, onTyping: (Boolean) -> Unit, actions: LookActions) = Column(
    Modifier.width(60.dp).fillMaxHeight().verticalScroll(rememberScrollState()).padding(vertical = Space.s4),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    if (actions.back != null) GlyphButton(Glyphs.Back, stringResource(R.string.back), actions.back)
    GlyphButton(Glyphs.Read, stringResource(R.string.look_pick), actions.pick)
    RefreshButton(view.state.check == Check.Asking, actions.refresh)
    GlyphButton(Glyphs.More, stringResource(R.string.look_more), actions.more)
    if (view.isPage) {
        GlyphButton(Glyphs.Pencil, stringResource(R.string.look_type_label), { onTyping(!typing) })
        PageWays(canAct, actions.act)
    }
}

/** What the bar says where there is none: over a corner of the picture. */
@Composable
private fun Caption(view: LookView, modifier: Modifier) = Row(
    modifier.background(Nyx.colors.card, KeyShape).padding(horizontal = Space.s12, vertical = Space.s8),
    horizontalArrangement = Arrangement.spacedBy(Space.s8),
    verticalAlignment = Alignment.CenterVertically,
) {
    if (!view.isPage) Tag(stringResource(R.string.look_view_only), Tone.Neutral)
    Age(view)
}

/** Under what cannot be tapped, so that nobody waits for a tap to do something. */
@Composable
private fun ViewOnly(bottom: Dp) = Row(
    Modifier.fillMaxWidth().padding(start = Space.s16, end = Space.s16, top = Space.s12, bottom = Space.s12 + bottom),
    horizontalArrangement = Arrangement.spacedBy(Space.s12),
    verticalAlignment = Alignment.CenterVertically,
) {
    Tag(stringResource(R.string.look_view_only), Tone.Neutral)
    Text(stringResource(R.string.look_view_only_text), style = NyxType.small, color = Nyx.colors.muted)
}

@Composable
private fun Seen(view: LookView, bottom: Dp, actions: LookActions) = Column(Modifier.fillMaxSize()) {
    val state = view.state
    val lost = !view.online || state.lost
    when {
        lost && state.picture != null -> Banner(
            stringResource(R.string.look_offline), Glyphs.Offline, Tone.Problem, UnderBar, stringResource(R.string.retry), actions.reconnect,
        )
        state.notDone != null -> Banner(state.notDone, Glyphs.Risk, Tone.Working, UnderBar, stringResource(R.string.look_fine), actions.forgetNotDone)
        state.check is Check.Failed && state.refused == null -> Banner(
            state.check.why ?: stringResource(R.string.look_no_answer), Glyphs.Risk, Tone.Working, UnderBar, stringResource(R.string.look_fine), actions.forgetNotDone,
        )
    }
    Box(Modifier.weight(1f).fillMaxWidth()) {
        when {
            state.refused != null && !lost -> Refused(state.refused, bottom, actions)
            state.picture != null -> {
                val touch = if (view.isPage && !lost && !state.paused) {
                    PageTouch({ actions.act(LookAct.Tap(it.x, it.y)) }, { dx, dy -> actions.act(LookAct.Scroll(dx, dy)) })
                } else {
                    null
                }
                Box(Modifier.fillMaxSize().background(Nyx.colors.sunken)) {
                    LivePicture(
                        state.picture,
                        stringResource(R.string.look_picture_of, view.name),
                        touch,
                        Modifier.alpha(if (lost || state.paused) 0.5f else 1f),
                    )
                }
                if (state.paused) Paused(actions.resume)
            }
            lost -> EmptyState(Glyphs.Offline, stringResource(R.string.look_offline_title), stringResource(R.string.look_offline_text), tone = Tone.Problem, bottom = bottom) {
                NyxButton(stringResource(R.string.try_again), actions.reconnect, Modifier.fillMaxWidth())
            }
            state.paused -> Paused(actions.resume)
            else -> Opening()
        }
    }
}

/** The Mac says why, and mostly what to do. It goes on trying by itself, so this goes away once that is done. */
@Composable
private fun Refused(words: String, bottom: Dp, actions: LookActions) =
    EmptyState(Glyphs.Read, stringResource(R.string.look_refused), words, tone = Tone.Quiet, bottom = bottom) {
        if (PERMISSION in words) {
            Text(stringResource(R.string.look_refused_permission), style = NyxType.note, color = Nyx.colors.muted, textAlign = TextAlign.Center)
            Spacer(Modifier.height(Space.s4))
        }
        NyxButton(stringResource(R.string.try_again), actions.refresh, Modifier.fillMaxWidth())
        NyxButton(stringResource(R.string.look_pick), actions.pick, Modifier.fillMaxWidth(), ButtonLook.Outlined)
    }

/** In the words of the Mac about it, however they go on. */
private const val PERMISSION = "Screen Recording"

@Composable
private fun Opening() = Box(Modifier.fillMaxSize().background(Nyx.colors.sunken), contentAlignment = Alignment.Center) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.s12)) {
        WorkingDots(28.dp)
        Text(stringResource(R.string.look_first), style = NyxType.stateText, color = Nyx.colors.muted)
    }
}

@Composable
private fun Paused(onResume: () -> Unit) = Box(
    Modifier.fillMaxSize().clickable(role = Role.Button, onClick = onResume),
    contentAlignment = Alignment.Center,
) {
    Text(
        stringResource(R.string.look_paused),
        Modifier.padding(Space.s24).background(Nyx.colors.card, KeyShape).padding(horizontal = Space.s20, vertical = Space.s16),
        style = NyxType.listTitle,
    )
}
