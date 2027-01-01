package dev.nyx.android.design.gallery

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.NoticeLine
import dev.nyx.android.agent.steps.StepGroup
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.EmptyState
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.ListCard
import dev.nyx.android.design.ListRow
import dev.nyx.android.design.Logo
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxCard
import dev.nyx.android.design.NyxSwitch
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuestionCard
import dev.nyx.android.design.RowDivider
import dev.nyx.android.design.SectionTitle
import dev.nyx.android.design.SheetHandle
import dev.nyx.android.design.SheetShape
import dev.nyx.android.design.SkeletonBar
import dev.nyx.android.design.Wordmark
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step.Kind
import dev.nyx.android.link.NoticeKind

/** The card of a tab, which stands between these two on the board, belongs to the home screen. */
@Composable
internal fun CardGallery() = BoardPart {
    QuestionCard("claude in api-server", "2 min", "Run the database migration on staging?") {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            NyxButton("Answer", {}, Modifier.weight(1f), ButtonLook.OnAccent)
            NyxButton("See terminal", {}, Modifier.weight(1f), ButtonLook.OnAccentOutlined)
        }
    }
    val step = AgentItem.Step("edit", Kind.Edit, "Edited timeout.ts", added = 12, removed = 4)
    val thought = AgentItem.Thought("thought", "The timer starts too late.", 10)
    StepGroup(listOf(thought, step, step.copy(id = "run", kind = Kind.Run, title = "Ran pnpm test")), open = true, onToggle = {}, onStep = {})
    Column {
        NoticeLine(AgentItem.Notice("worked", NoticeKind.Worked, "Worked for 51s"), onOpen = {})
        NoticeLine(AgentItem.Notice("recap", NoticeKind.Recap, "Recap", "The login holds now."), onOpen = {})
        NoticeLine(AgentItem.Notice("error", NoticeKind.Error, "API Error: 529 Overloaded"), onOpen = {})
    }
}

@Composable
internal fun ListGallery() = BoardPart {
    Column {
        SectionTitle("Paired Macs")
        ListCard {
            ListRow("MacBook Pro", note = "Connected through Tailscale", glyph = Glyphs.Laptop, onClick = {})
            RowDivider(afterGlyph = true)
            ListRow("Pair another Mac", glyph = Glyphs.Plus, onClick = {})
        }
    }
    ListCard {
        ListRow("An agent finishes", note = "Silent") { NyxSwitch(true, {}) }
        RowDivider()
        ListRow("A long command ends", note = "Over 1 minute") { NyxSwitch(false, {}) }
    }
}

/** The sheet itself is a window of its own; this is its content on its surface, as the board draws it. */
@Composable
internal fun SheetGallery() = BoardPart {
    Box(
        Modifier.fillMaxWidth().height(236.dp).clip(RoundedCornerShape(24.dp)).background(Nyx.colors.sunken)
            .background(Nyx.colors.scrim),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Column(
            Modifier.fillMaxWidth().background(Nyx.colors.card, SheetShape).padding(horizontal = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            SheetHandle()
            Text("Unpair MacBook Pro?", Modifier.fillMaxWidth(), style = NyxType.sheetTitle)
            Row(Modifier.padding(top = 14.dp, bottom = 20.dp), Arrangement.spacedBy(10.dp)) {
                NyxButton("Keep it", {}, Modifier.weight(1f), ButtonLook.Outlined)
                NyxButton("Unpair", {}, Modifier.weight(1f), ButtonLook.Danger)
            }
        }
    }
}

@Composable
internal fun MarkGallery() = BoardPart {
    Row(horizontalArrangement = Arrangement.spacedBy(22.dp), verticalAlignment = Alignment.CenterVertically) {
        Logo(84.dp)
        Logo(44.dp)
        Logo(24.dp)
        Wordmark()
    }
}

@Composable
internal fun StateGallery() = BoardPart {
    Box(Modifier.height(400.dp)) {
        EmptyState(Glyphs.Workspace, "No tabs open", "NyX is running on your Mac, with nothing in it yet.") {
            NyxButton("New tab", {}, Modifier.fillMaxWidth(), glyph = Glyphs.Plus)
        }
    }
    NyxCard(Modifier.fillMaxWidth()) {
        SkeletonBar(17.dp, Modifier.fillMaxWidth(0.45f))
        SkeletonBar(12.dp, Modifier.fillMaxWidth(0.7f))
    }
}

@BoardPreview @Composable private fun Cards() = Board { CardGallery() }

@BoardPreview @Composable private fun Lists() = Board { ListGallery() }

@BoardPreview @Composable private fun Sheets() = Board { SheetGallery() }

@BoardPreview @Composable private fun Marks() = Board { MarkGallery() }

@BoardPreview @Composable private fun States() = Board { StateGallery() }
