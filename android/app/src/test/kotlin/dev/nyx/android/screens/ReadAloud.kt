package dev.nyx.android.screens

import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import org.junit.Assert.assertTrue

/** More than this many of its own, and Compose ends the app while the element is read. */
private const val MOST_ACTIONS = 31

/** An element says a few lines at the most. A whole terminal or conversation in one is read for minutes. */
private const val LONGEST = 4_000

/**
 * Reads everything there is, as a screen reader does: each element is asked for, has a name when something can be done with
 * it, and has no more actions than an element can have. Says how many there were.
 */
fun ComposeContentTestRule.readAloud(): Int {
    val roots = onAllNodes(isRoot()).fetchSemanticsNodes()
    return runOnUiThread { roots.sumOf { root -> read(root) } }
}

/** The same over [pages] pages of the list that is the longest here. */
fun ComposeContentTestRule.readAloudDown(pages: Int = 6): Int {
    var read = readAloud()
    repeat(pages) {
        onAllNodes(hasScrollToIndexAction())[0].performTouchInput { swipeUp(durationMillis = 100) }
        settle(100)
        read += readAloud()
    }
    return read
}

private fun read(node: SemanticsNode): Int {
    val said = said(node)
    val actions = node.config.getOrNull(SemanticsActions.CustomActions).orEmpty()
    assertTrue("$said has ${actions.size} actions", actions.size <= MOST_ACTIONS)
    assertTrue("an action of $said has no name", actions.all { it.label.isNotBlank() })
    val canDo = SemanticsActions.OnClick in node.config || SemanticsActions.OnLongClick in node.config
    // What has gone out of view is not read, and a link is read with the text it is in.
    val counts = !node.boundsInRoot.isEmpty && node.config.none { (key, _) -> key.name == "LinkTestMarker" }
    if (canDo && counts) assertTrue("nothing says what this does: ${node.config}", said.isNotBlank())
    assertTrue("${said.take(80)} goes on for ${said.length} letters", said.length <= LONGEST)
    val info: AccessibilityNodeInfo? = (node.root as ViewRootForTest).view.accessibilityNodeProvider.createAccessibilityNodeInfo(node.id)
    info?.actionList
    return 1 + node.children.sumOf(::read)
}

private fun said(node: SemanticsNode): String = with(node.config) {
    listOfNotNull(
        getOrNull(SemanticsProperties.ContentDescription)?.joinToString(),
        getOrNull(SemanticsProperties.Text)?.joinToString { it.text },
        getOrNull(SemanticsProperties.EditableText)?.text,
        getOrNull(SemanticsProperties.StateDescription),
        getOrNull(SemanticsActions.OnClick)?.label,
        getOrNull(SemanticsActions.OnLongClick)?.label,
    ).joinToString(" ").trim()
}
