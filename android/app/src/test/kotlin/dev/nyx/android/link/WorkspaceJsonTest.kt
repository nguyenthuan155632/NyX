package dev.nyx.android.link

import dev.nyx.android.link.fake.SampleWorkspace
import org.junit.Assert.assertEquals
import org.junit.Test

class WorkspaceJsonTest {
    @Test
    fun `a workspace survives the round trip`() {
        for (workspace in listOf(SampleWorkspace.waiting(1_800_000_000), SampleWorkspace.quiet(1_800_000_000))) {
            val json = WorkspaceJson.encodeToString(workspace)
            assertEquals(workspace, WorkspaceJson.decodeFromString<Workspace>(json))
        }
    }

    @Test
    fun `the field names are the ones the Mac uses`() {
        val json = """
            {"windows":[{"id":1,"number":2,"tabs":[{"id":3,"title":"web","folder":"~/code/web","branch":null,
            "layout":{"type":"split","vertical":true,"ratio":0.25,
            "first":{"type":"pane","pane":4},"second":{"type":"pane","pane":5}},
            "panes":[{"id":4,"name":"claude","kind":"Agent","state":"Waiting","since":1800000000,"question":"Go on?"},
            {"id":5,"name":"tests","kind":"Command","state":"Finished","detail":"all passed"}]}]}]}
        """.replace("\n", "").replace("  ", "").trim()
        val workspace = Workspace(
            listOf(
                Window(
                    1,
                    2,
                    listOf(
                        Tab(
                            3,
                            "web",
                            "~/code/web",
                            null,
                            Layout.Split(true, 0.25f, Layout.Leaf(4), Layout.Leaf(5)),
                            listOf(
                                Pane(
                                    4,
                                    "claude",
                                    Pane.Kind.Agent,
                                    Pane.State.Waiting,
                                    since = 1_800_000_000,
                                    question = "Go on?",
                                ),
                                Pane(5, "tests", Pane.Kind.Command, Pane.State.Finished, "all passed"),
                            ),
                        ),
                    ),
                ),
            ),
        )
        assertEquals(json, WorkspaceJson.encodeToString(workspace))
        assertEquals(workspace, WorkspaceJson.decodeFromString<Workspace>(json))
    }

    @Test
    fun `a field from a newer Mac is skipped`() {
        assertEquals(
            Workspace(emptyList()),
            WorkspaceJson.decodeFromString<Workspace>("""{"windows":[],"theme":"night"}"""),
        )
    }
}
