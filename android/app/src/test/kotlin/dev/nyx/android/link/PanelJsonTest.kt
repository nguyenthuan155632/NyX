package dev.nyx.android.link

import dev.nyx.android.link.fake.SampleChanges
import dev.nyx.android.link.fake.SampleFindings
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.ListSerializer
import org.junit.Assert.assertEquals
import org.junit.Test

private const val NOW = 1_800_000_000L

class PanelJsonTest {
    private fun <T> survives(serializer: KSerializer<T>, value: T) =
        assertEquals(value, LinkJson.decodeFromString(serializer, LinkJson.encodeToString(serializer, value)))

    @Test
    fun `everything of the Git panel survives the round trip`() {
        survives(ListSerializer(Repo.serializer()), SampleChanges.repos)
        survives(GitStatus.serializer(), SampleChanges.apiServer)
        for (file in SampleChanges.apiServer.files + SampleChanges.web.files) {
            survives(FileDiff.serializer(), SampleChanges.diff(file.path)!!)
        }
        survives(CommitDone.serializer(), CommitDone("4f2a91c", "Fix", 2))
        survives(GitRefusal.serializer(), SampleChanges.refusal)
    }

    @Test
    fun `everything of the reviews survives the round trip`() {
        for (reviews in listOf(SampleFindings.reviews(NOW), SampleFindings.repaired(NOW), SampleFindings.stopped(NOW))) {
            survives(ListSerializer(Review.serializer()), reviews)
            for (finding in reviews.flatMap { it.findings }) {
                survives(FindingLines.serializer(), SampleFindings.lines(finding)!!)
            }
        }
        survives(ListSerializer(AgentTarget.serializer()), SampleFindings.agents)
    }

    @Test
    fun `what is loaded survives in all three forms`() {
        val serializer = Loaded.serializer(GitStatus.serializer())
        survives(serializer, Loaded.Loading)
        survives(serializer, Loaded.Failed("Not a repository."))
        survives(serializer, Loaded.Ready(SampleChanges.apiServer, stale = true, readAt = NOW))
        assertEquals("""{"type":"loading"}""", LinkJson.encodeToString(serializer, Loaded.Loading))
    }

    @Test
    fun `the field names are the ones the Mac uses`() {
        assertEquals(
            ChangedFile("a.ts", ChangedFile.Kind.Untracked, staged = false, added = 3, removed = 0),
            LinkJson.decodeFromString<ChangedFile>(
                """{"path":"a.ts","kind":"Untracked","staged":false,"added":3,"removed":0,"mode":"100644"}""",
            ),
        )
        assertEquals(
            DiffLine(DiffLine.Kind.Removed, 4, null, "x"),
            LinkJson.decodeFromString<DiffLine>("""{"kind":"Removed","old":4,"new":null,"text":"x"}"""),
        )
    }
}
