package dev.nyx.android.link

import dev.nyx.android.link.fake.SampleConversation
import org.junit.Assert.assertEquals
import org.junit.Test

class AgentJsonTest {
    private inline fun <reified T> assertRoundTrip(value: T) =
        assertEquals(value, AgentJson.decodeFromString<T>(AgentJson.encodeToString(value)))

    @Test
    fun `a conversation survives the round trip`() {
        val items = SampleConversation.working + SampleConversation.finished
        val opened = items.map { if (it is AgentItem.Step) it.copy(detail = SampleConversation.detail(it)) else it }
        assertRoundTrip(items)
        assertRoundTrip(opened)
    }

    @Test
    fun `the files of a prompt are a name and a size`() = assertEquals(
        AgentItem.Prompt("1", "", files = listOf(SentFile("notes.txt", 312), SentFile("b"))),
        AgentJson.decodeFromString<AgentItem>(
            """{"type":"prompt","id":"1","text":"","files":[{"name":"notes.txt","size":312,"kind":"file"},{"name":"b","kind":"file"}]}""",
        ),
    )

    @Test
    fun `asks survive the round trip`() {
        assertRoundTrip<AgentAsk>(SampleConversation.permission(1))
        assertRoundTrip<AgentAsk>(SampleConversation.risky(1))
        assertRoundTrip<AgentAsk>(SampleConversation.choice(1))
    }

    @Test
    fun `every status survives the round trip`() {
        for (status in listOf(
            AgentStatus.Loading,
            AgentStatus.Ready,
            AgentStatus.Working("Editing a.ts"),
            AgentStatus.Working(),
            AgentStatus.Waiting,
            AgentStatus.Finished,
            AgentStatus.Stopped("It ended."),
            AgentStatus.ReadOnly(AgentStatus.Waiting),
            AgentStatus.Unavailable,
        )) assertRoundTrip<AgentStatus>(status)
    }

    @Test
    fun `the names are the ones the Mac uses, and new fields are passed over`() {
        val items = AgentJson.decodeFromString<List<AgentItem>>(
            """
            [{"type":"prompt","id":"1","text":"Fix it","at":5,"mood":"calm"},
             {"type":"message","id":"2","markdown":"**Done**"},
             {"type":"step","id":"3","kind":"Run","title":"Ran tests","result":"1 failed","failed":true,
              "detail":{"type":"output","text":"no"}},
             {"type":"step","id":"4","kind":"Edit","title":"Edited a.ts","added":1,"removed":0,
              "detail":{"type":"diff","lines":[{"kind":"Added","text":"x","number":7}]}}]
            """,
        )
        assertEquals(
            listOf(
                AgentItem.Prompt("1", "Fix it"),
                AgentItem.Message("2", "**Done**"),
                AgentItem.Step(
                    "3", AgentItem.Step.Kind.Run, "Ran tests",
                    result = "1 failed", failed = true, detail = StepDetail.Output("no"),
                ),
                AgentItem.Step(
                    "4", AgentItem.Step.Kind.Edit, "Edited a.ts",
                    added = 1, removed = 0, detail = StepDetail.Diff(listOf(EditLine(EditLine.Kind.Added, "x", 7))),
                ),
            ),
            items,
        )
    }

    @Test
    fun `thoughts and notices are read, a kind that is new as info, and a type that is new costs nothing`() {
        val items = AgentJson.decodeFromString<List<AgentItem>>(
            """
            [{"type":"thought","id":"1"},
             {"type":"thought","id":"2","text":"Hm","seconds":10},
             {"type":"notice","id":"3","kind":"worked","title":"Worked for 51s"},
             {"type":"notice","id":"4","kind":"weather","title":"Rain","text":"All day"},
             {"type":"hologram","id":"5","shape":{"sides":6}},
             {"type":"message","id":"6","markdown":"Done"}]
            """,
        )
        assertEquals(
            listOf(
                AgentItem.Thought("1"),
                AgentItem.Thought("2", "Hm", 10),
                AgentItem.Notice("3", NoticeKind.Worked, "Worked for 51s"),
                AgentItem.Notice("4", NoticeKind.Info, "Rain", "All day"),
                AgentItem.Unknown("5"),
                AgentItem.Message("6", "Done"),
            ),
            items,
        )
    }

    @Test
    fun `every kind of notice has the name of the Mac`() {
        assertRoundTrip(SampleConversation.noticed)
        val names = listOf("worked", "interrupted", "compacted", "summary", "recap", "info", "task", "agent", "scheduled", "error")
        assertEquals(names, NoticeKind.entries.map { AgentJson.encodeToString(it).trim('"') })
        assertEquals(NoticeKind.entries.toList(), names.map { AgentJson.decodeFromString<NoticeKind>("\"$it\"") })
    }
}
