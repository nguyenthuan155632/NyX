package dev.nyx.android.pair

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.core.content.getSystemService
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.LinkReading
import dev.nyx.android.link.NyxLink
import kotlinx.coroutines.flow.MutableStateFlow

private val PairLinkText = Regex("""nyx://pair\?\S+""", RegexOption.IGNORE_CASE)

/** A link has a few hosts, a code and a name. What is longer is something else. */
private const val LONGEST = 2_000

/** The pairing link somewhere in [text], or an empty text, which nobody takes for one. */
internal fun pairLinkIn(text: CharSequence?): String =
    PairLinkText.find(text ?: "")?.value?.takeIf { it.length <= LONGEST }.orEmpty()

/** The text another app shared or the link it opened, or null when [intent] is about something else. */
fun incomingPairLink(intent: Intent?): String? {
    if (intent == null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    return when (intent.action) {
        // A file has a way of its own.
        Intent.ACTION_SEND -> if (intent.hasExtra(Intent.EXTRA_STREAM) || intent.type?.startsWith("image/") == true) null else pairLinkIn(intent.getCharSequenceExtra(Intent.EXTRA_TEXT))
        Intent.ACTION_VIEW -> intent.data?.takeIf { it.scheme == "nyx" && it.host == "pair" }?.let { pairLinkIn("$it") }
        else -> null
    }
}

/** Reads the clipboard, which Android tells the user of: only for a tap that asks for it. */
internal fun Context.copiedPairLink(): String =
    pairLinkIn(getSystemService<ClipboardManager>()?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this))

/**
 * Asks about the link in [incoming], wherever it came from. This is the only way from a link to a pairing.
 * [paired] is the Mac whose place the new one would take.
 */
@Composable
fun PairLinkHost(link: NyxLink, incoming: MutableStateFlow<String?>, paired: String?) {
    val payload = incoming.collectAsStateWithLifecycle().value ?: return
    // One that comes while the sheet of the last slides away has a sheet of its own: that one would stay, and not be seen.
    key(payload) {
        val reading by produceState<LinkReading?>(null) { value = link.readLink(payload) }
        PairLinkSheet(
            reading ?: return,
            paired,
            onPair = { link.pairScanned(payload) },
            onDismiss = { incoming.compareAndSet(payload, null) },
        )
    }
}

/** Without what cannot be seen, some of which turns the text around it. */
internal fun shownName(name: String): String =
    name.filterNot { it.isISOControl() || it.category == CharCategory.FORMAT }.trim().take(40)

@Composable
fun PairLinkSheet(reading: LinkReading, paired: String?, onPair: () -> Unit, onDismiss: () -> Unit) =
    NyxSheet(onDismiss) { close ->
        val offer = reading as? LinkReading.Offer
        // The name is whatever the link says, so it gets little room, and the address stands beside it.
        val name = offer?.macName?.let(::shownName)?.ifEmpty { null }
        Text(
            when {
                offer == null -> stringResource(R.string.pair_link_wrong)
                name == null -> stringResource(R.string.pair_link_ask_unnamed)
                else -> stringResource(R.string.pair_link_ask, name)
            },
            Modifier.semantics { heading() },
            style = NyxType.sheetTitle,
        )
        if (offer != null) Text(offer.address, style = NyxType.path, color = Nyx.colors.ink)
        Text(
            when (reading) {
                is LinkReading.Offer -> stringResource(R.string.pair_link_ask_text)
                LinkReading.NoLink -> stringResource(R.string.pair_link_none)
                LinkReading.NotTailscale -> stringResource(R.string.pair_not_tailscale)
            },
            style = NyxType.note,
            color = Nyx.colors.muted,
        )
        if (offer == null) {
            NyxButton(stringResource(R.string.done), { close {} }, Modifier.fillMaxWidth())
        } else {
            if (paired != null) {
                Text(stringResource(R.string.pair_link_replaces, paired), style = NyxType.note, color = Nyx.colors.muted)
            }
            NyxButton(stringResource(R.string.pair), { close(onPair) }, Modifier.fillMaxWidth())
            NyxButton(stringResource(R.string.cancel), { close {} }, Modifier.fillMaxWidth(), ButtonLook.Outlined)
        }
    }
