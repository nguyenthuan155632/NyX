package dev.nyx.android.findings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.NyxButton
import dev.nyx.android.link.Finding

enum class FindingAction(@param:StringRes val label: Int, val isMain: Boolean = false) {
    AskRepair(R.string.finding_ask_repair, isMain = true),
    SeeRepair(R.string.finding_see_repair, isMain = true),
    ReviewAgain(R.string.finding_review_again, isMain = true),
    Acknowledge(R.string.finding_acknowledge),
    SeeNow(R.string.finding_see_now),
    SeeThen(R.string.finding_see_then),
    Reopen(R.string.finding_reopen),
    Dismiss(R.string.finding_dismiss),
}

/**
 * What can be done about a finding. [now] is whether the lines of now are shown for a stale one, [repair] whether
 * what a repair changed can be shown.
 */
fun actionsOf(finding: Finding, now: Boolean = false, repair: Boolean = false): List<FindingAction> = when (finding.standing) {
    Standing.Open, Standing.Failed, Standing.Assigned ->
        listOf(FindingAction.AskRepair, FindingAction.Acknowledge, FindingAction.Dismiss)
    Standing.Acknowledged -> listOf(FindingAction.AskRepair, FindingAction.Reopen, FindingAction.Dismiss)
    Standing.Repaired -> listOfNotNull(FindingAction.SeeRepair.takeIf { repair }, FindingAction.Reopen)
    Standing.Stale -> listOf(
        FindingAction.ReviewAgain,
        if (now) FindingAction.SeeThen else FindingAction.SeeNow,
        FindingAction.Dismiss,
    )
    Standing.Dismissed -> listOf(FindingAction.Reopen)
}

/** Reading is possible without the Mac. */
private val FindingAction.isReading get() = when (this) {
    FindingAction.SeeRepair, FindingAction.SeeNow, FindingAction.SeeThen -> true
    else -> false
}

fun FindingsModel.act(action: FindingAction, finding: Finding) = when (action) {
    FindingAction.AskRepair -> askRepair(finding)
    FindingAction.SeeRepair -> showRepair()
    FindingAction.ReviewAgain -> reviewAgain(finding)
    FindingAction.Acknowledge -> acknowledge(finding)
    FindingAction.SeeNow, FindingAction.SeeThen -> turn()
    FindingAction.Reopen -> reopen(finding)
    FindingAction.Dismiss -> dismiss(finding)
}

@Composable
private fun ActionPill(
    action: FindingAction,
    size: ButtonSize,
    online: Boolean,
    onAction: (FindingAction) -> Unit,
    modifier: Modifier = Modifier,
    padding: Dp = 20.dp,
) = NyxButton(
    stringResource(action.label),
    { onAction(action) },
    modifier,
    look = if (action.isMain) ButtonLook.Primary else ButtonLook.Outlined,
    size = size,
    enabled = online || action.isReading,
    glyph = Glyphs.Repair.takeIf { action == FindingAction.AskRepair },
    inset = padding,
)

/** The actions at the bottom of a page that has the finding for itself. */
@Composable
fun ActionBar(actions: List<FindingAction>, online: Boolean, bottom: Dp, onAction: (FindingAction) -> Unit) {
    val (main, others) = actions.partition { it.isMain }
    Column {
        Divider()
        Column(
            Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 6.dp + bottom),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            for (action in main) ActionPill(action, ButtonSize.Main, online, onAction, Modifier.fillMaxWidth())
            // Two of these stand side by side on a narrow phone, unless its letters are so large that a word would break.
            if (LocalDensity.current.fontScale > 1.3f) {
                for (action in others) ActionPill(action, ButtonSize.Regular, online, onAction, Modifier.fillMaxWidth(), 12.dp)
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    for (action in others) ActionPill(action, ButtonSize.Regular, online, onAction, Modifier.weight(1f), 12.dp)
                }
            }
        }
    }
}

/** The same actions inside of the card, where the finding stands beside its list. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ActionFlow(actions: List<FindingAction>, online: Boolean, onAction: (FindingAction) -> Unit) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        for (action in actions) ActionPill(action, ButtonSize.Small, online, onAction)
    }
}
