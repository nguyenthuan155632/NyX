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
}
