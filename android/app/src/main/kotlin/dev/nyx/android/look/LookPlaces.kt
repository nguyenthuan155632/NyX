package dev.nyx.android.look

import dev.nyx.android.R
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.Pane
import dev.nyx.android.link.Tab
import dev.nyx.android.link.Workspace
import dev.nyx.android.link.pane
import dev.nyx.android.words.Words
import dev.nyx.android.words.tabCount

/** What to look at from a pane of a tab: the page of that tab when it has one, else the window. */
fun Workspace?.lookFrom(window: Long, tab: Long): LookTarget {
    val web = this?.windows.orEmpty().flatMap { it.tabs }.find { it.id == tab }?.panes?.find { it.kind == Pane.Kind.Web }
    return if (web != null) LookTarget(LookTarget.Kind.Pane, web.id) else LookTarget(LookTarget.Kind.Window, window)
}

/** The tab [pane] is in, with its window. */
fun Workspace?.tabOf(pane: Long): Pair<Long, Tab>? = this?.windows.orEmpty()
    .firstNotNullOfOrNull { window -> window.tabs.find { tab -> tab.panes.any { it.id == pane } }?.let { window.id to it } }

/** A heading and what can be looked at under it. */
class LookGroup(val title: Int, val offers: List<LookOffer>)

/** Pages first: they are what an agent mostly works on. */
fun lookGroups(offers: List<LookOffer>): List<LookGroup> = listOf(
    LookGroup(R.string.look_pages, offers.filter { it.isWeb }),
    LookGroup(R.string.look_windows, offers.filter { it.target.kind == LookTarget.Kind.Window }),
    LookGroup(R.string.look_screens, offers.filter { it.target.kind == LookTarget.Kind.Screen }),
    LookGroup(R.string.look_panes, offers.filter { it.target.kind == LookTarget.Kind.Pane && !it.isWeb }),
).filter { it.offers.isNotEmpty() }

/** What it is called. A page changes its name with every link, and only the workspace hears of that by itself. */
fun lookName(target: LookTarget, offer: LookOffer?, workspace: Workspace?, words: Words): String {
    val now = if (target.kind == LookTarget.Kind.Pane) workspace.pane(target.id)?.name else null
    listOf(now, offer?.name).firstOrNull { !it.isNullOrBlank() }?.let { return it }
    return when (target.kind) {
        LookTarget.Kind.Pane -> words.text(R.string.look_a_page)
        LookTarget.Kind.Window -> workspace?.windows?.find { it.id == target.id }?.let { words.text(R.string.home_window, it.number) }
            ?: words.text(R.string.look_a_window)
        LookTarget.Kind.Screen -> words.text(R.string.look_a_screen)
    }
}

/** What stands under the name in a list: where a page is, how much a window holds, and how large a screen is. */
fun lookNote(offer: LookOffer, workspace: Workspace?, words: Words): String? = when (offer.target.kind) {
    LookTarget.Kind.Pane -> offer.address?.let(::shortAddress)
        ?: workspace.tabOf(offer.target.id)?.second?.title?.takeIf { it.isNotBlank() }?.let { words.text(R.string.look_in_tab, it) }
    LookTarget.Kind.Window -> workspace?.windows?.find { it.id == offer.target.id }?.let {
        words.text(R.string.look_window_tabs, words.text(R.string.home_window, it.number), tabCount(it.tabs.size, words))
    }
    LookTarget.Kind.Screen -> if (offer.width != null && offer.height != null) words.text(R.string.look_size, offer.width, offer.height) else null
}

/** "example.com/cart": without what every address has, and without what comes after the "?", which is long and may be private. */
internal fun shortAddress(address: String): String? {
    val plain = address.substringBefore('?').substringBefore('#')
    if (plain.startsWith("about:") || plain.startsWith("data:")) return null
    val whole = plain.substringAfter("://")
    // A name and a password may stand before the host.
    val host = whole.substringBefore('/').substringAfterLast('@')
    return (host + whole.removePrefix(whole.substringBefore('/'))).trimEnd('/').ifEmpty { null }
}

/** Only a page can be tapped. */
fun isPage(target: LookTarget, offer: LookOffer?, workspace: Workspace?): Boolean =
    offer?.isWeb ?: (target.kind == LookTarget.Kind.Pane && workspace.pane(target.id)?.kind == Pane.Kind.Web)
