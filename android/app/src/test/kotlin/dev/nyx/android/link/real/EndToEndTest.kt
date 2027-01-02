package dev.nyx.android.link.real

import dev.nyx.android.attach.onPhone
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentStatus
import dev.nyx.android.link.CloseAnswer
import dev.nyx.android.link.Feature
import dev.nyx.android.link.Finding
import dev.nyx.android.link.GitRefused
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookNews
import dev.nyx.android.link.NotTaken
import dev.nyx.android.link.SentFile
import dev.nyx.android.link.TermKey
import dev.nyx.android.link.TermScreen
import dev.nyx.android.link.TermShot
import dev.nyx.android.link.TermStatus
import dev.nyx.android.link.Upload
import dev.nyx.android.link.pane
import dev.nyx.android.link.Pane
import dev.nyx.android.link.panes
import dev.nyx.android.link.valueOrNull
import dev.nyx.android.words.phoneWords
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The whole way: these links, the Rust library built for this computer, and `fake_mac` at the other end. It runs
 * when the two are built and `NYX_END_TO_END=1` is set; the README says how.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class EndToEndTest {
    private val root = File("../..").canonicalFile
    private val library = File(root, "android/core/target/debug")
    private val folder = Files.createTempDirectory("nyx-end-to-end").toFile()
    private val problems = mutableListOf<String>()

    private inner class FakeMac {
        private val process = ProcessBuilder("$root/target/debug/examples/fake_mac", "$PORT")
            .redirectErrorStream(true)
            .apply { environment()["TMPDIR"] = folder.path }
            .start()
        private val output = process.inputStream.bufferedReader()
        val code = generateSequence { output.readLine() }.first { it.startsWith("code: ") }.removePrefix("code: ")

        init {
            Thread { runCatching { output.forEachLine {} } }.start()
        }

        fun stop() {
            process.destroy()
            process.waitFor()
        }
    }

    private suspend fun <T> Flow<T>.until(what: (T) -> Boolean): T = withTimeout(30_000) { first(what) }

    private fun TermScreen?.has(text: String) =
        this?.lines.orEmpty().any { line -> text in line.runs.joinToString("") { it.text } }

    @Test
    fun `a Mac is paired, read, typed into, answered and found again`() = runBlocking {
        assumeTrue(System.getenv("NYX_END_TO_END") == "1")
        assertTrue("build core first", File(library, System.mapLibraryName("nyx_core")).exists())
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default.limitedParallelism(1))
        var mac = FakeMac()
        try {
            val link = RustLink(
                NativeCore(), MemoryStore(), ScriptedNetwork(), emptyFlow(), Phone("Pixel", "0.1.0"),
                phoneWords(), DialRules(local = true), scope,
            )
            scope.launch { link.problems.collect { problems += it } }
            val terminals = RustTerminalLink(link.wire)
            val agents = RustAgentLink(link.wire)
            val git = RustGitLink(link.wire)
            val findings = RustFindingsLink(link.wire)
            val look = RustLookLink(link.wire)
            val usage = RustUsageLink(link.wire)

            link.pairAt("127.0.0.1:$PORT", mac.code)
            link.state.until { it is LinkState.JustPaired }
            link.acknowledgePaired()
            link.workspace.until { it != null }
            assertEquals(Feature.entries.toSet(), link.features.value)

            // The terminal.
            val shell = terminals.open(31)
            shell.status.until { it == TermStatus.Live }
            "echo Tiếng Việt 🎉".forEach { shell.type(it.toString()) }
            shell.key(TermKey.Enter)
            shell.screen.until { it.has("Tiếng Việt 🎉") }
            shell.type("seq 700")
            shell.key(TermKey.Enter)
            val screen = checkNotNull(shell.screen.until { it.has("700") })
            val lines = shell.history(screen.top, 650)!!
            assertEquals(650, lines.lines.size)

            // The pictures in a terminal, on the screen and after they went up.
            val gallery = terminals.open(11)
            val (wide, tall) = checkNotNull(gallery.screen.until { it?.pictures?.size == 2 }).pictures
            assertTrue(wide.col < tall.col)
            val shot = gallery.picture(wide.id, 480) as TermShot.Ready
            assertEquals("image/png", shot.picture.mime)
            assertTrue((gallery.picture("another", 480) as TermShot.Failed).gone)
            val line = gallery.screen.value!!.top + wide.row
            gallery.type("thumbs 150")
            gallery.key(TermKey.Enter)
            gallery.type("seq 100")
            gallery.key(TermKey.Enter)
            val after = checkNotNull(gallery.screen.until { it.has("100") && it?.pictures?.isEmpty() == true })
            val above = gallery.history(after.top, 500)!!
            assertEquals(line, above.first + above.pictures.first { it.id == wide.id }.row)
            assertEquals("all are told of, in several parts", 152, above.pictures.size)
            assertEquals(null, above.picturesLeftOut)
            shell.type("colours")
            shell.key(TermKey.Enter)
            shell.screen.until { it.has("inverse") }
            shell.type("wide")
            shell.key(TermKey.Enter)
            shell.screen.until { it.has("日本語") }

            // Another pane, and away again.
            shell.split(right = true)
            val added = link.workspace.until { it.panes().size == 6 }.panes().last { it.id > 100 }.id
            assertEquals(CloseAnswer.Closed, terminals.open(added).closePane(force = false))
            val server = terminals.open(12)
            val asked = server.closePane(force = false) as CloseAnswer.Running
            assertEquals("pnpm dev", asked.command)
            assertEquals("it is told again", asked, server.closePane(force = true, "something else"))

            // Another agent like one that is there, and none like a shell.
            val like = agents.startLike(11)!!
            link.workspace.until { it.pane(like)?.kind == Pane.Kind.Agent }
            agents.open(like).run {
                status.until { it == AgentStatus.Ready }
                close()
            }
            assertEquals(null, agents.startLike(31))
            withTimeout(5_000) { while (problems.isEmpty()) delay(10) }
            assertEquals("Couldn’t start a new session: there is no agent in this pane.", problems.removeAt(0))

            // The conversation.
            val talk = agents.open(11)
            talk.status.until { it is AgentStatus.Working }
            talk.older()
            talk.items.until { it.size > 60 }
            val ask = checkNotNull(link.workspace.until { it.pane(11)?.ask != null }.pane(11)?.ask)
            assertTrue(ask is AgentAsk.Permission)
            talk.approve("an old one")
            talk.approve(ask.id)
            val choice = checkNotNull(talk.ask.until { it is AgentAsk.Choice })
            agents.answers(11).choose(choice.id, 1)
            talk.ask.until { (it as? AgentAsk.Permission)?.isGrave == true }

            // Pictures for the agent, and into the terminal.
            val uploads = RustUploadLink(link.wire)
            val drawn = Upload(File(root, SAMPLE_PICTURE), "image/png", "sketch.png")
            val sent = mutableListOf<Int>()
            val word = uploads.upload(drawn) { sent += it }.getOrThrow()
            assertEquals(drawn.size, sent.last())
            assertEquals(NotTaken.Why.Asks, (uploads.reply(11, "look", listOf(word)).exceptionOrNull() as NotTaken).why)
            talk.deny(talk.ask.value!!.id)
            talk.ask.until { it == null }
            uploads.reply(11, "", listOf(word)).getOrThrow()
            val prompt = talk.items.until { (it.lastOrNull { item -> item is AgentItem.Prompt } as? AgentItem.Prompt)?.pictures?.size == 1 }
                .last { it is AgentItem.Prompt }
            val shown = agents.picture(11, prompt.id, (prompt as AgentItem.Prompt).pictures.single().id, 800)
            assertTrue(shown is Loaded.Ready)
            uploads.paste(31, word).getOrThrow()

            // Any other file, larger than a picture may be.
            assertEquals(32 * 1024 * 1024, link.limits.value.file)
            val notes = Upload(onPhone(13 * 1024 * 1024), "text/plain", "notes.txt", Upload.Kind.Document)
            uploads.reply(11, "", listOf(uploads.upload(notes).getOrThrow())).getOrThrow()
            talk.items.until { all -> all.any { (it as? AgentItem.Prompt)?.files == listOf(SentFile("notes.txt", 13L * 1024 * 1024)) } }
            shell.screen.until { it.has("uploads") }
            assertEquals(NotTaken.Why.Gone, (uploads.paste(31, "unknown").exceptionOrNull() as NotTaken).why)

            val step = talk.items.value.last { it is AgentItem.Step }
            talk.detail(step.id)
            talk.items.until { items -> items.any { (it as? AgentItem.Step)?.detail != null } }

            // The repositories and the review.
            val looking = scope.launch {
                launch { git.repos.collect {} }
                launch { findings.reviews.collect {} }
            }
            val repo = git.repos.until { !it.isNullOrEmpty() }!!.first().id
            val watching = scope.launch { git.status(repo).collect {} }
            val file = git.status(repo).until { it.valueOrNull() != null }.valueOrNull()!!.files.first { !it.staged }
            git.diff(repo, file.path, staged = false).getOrThrow()
            git.stage(repo, listOf(file.path)).getOrThrow()
            git.status(repo).until { status -> status.valueOrNull()?.files?.find { it.path == file.path }?.staged == true }
            assertTrue(git.commit(repo, "refuse this").exceptionOrNull() is GitRefused)
            assertEquals(2, git.commit(repo, "Fix it").getOrThrow().files)
            val finding = findings.reviews.until { it.valueOrNull() != null }.valueOrNull()!!.first().findings.first()
            findings.acknowledge(finding.id).getOrThrow()
            findings.reviews.until { reviews ->
                reviews.valueOrNull()?.first()?.findings?.first()?.status == Finding.Status.Acknowledged
            }
            findings.lines(finding.id).getOrThrow()
            assertEquals(2, findings.agents.value.size)

            // How much the agents have used.
            val (first, second) = usage.usage(fresh = false).getOrThrow().programs
            assertEquals(listOf(12, 41, 66) to "Opus", first.windows.map { it.usedPct } to first.windows.last().label)
            assertEquals(listOf(false, true), listOf(first, second).map { it.isFromStatusLine })
            assertTrue(usage.usage(fresh = true).getOrThrow().programs.first().seenAt!! > first.seenAt!!)

            // The page and the notes.
            val page = look.targets().getOrThrow().first { it.isWeb }
            look.watch(page.target, 800, 500).until { it is LookNews.Shot }
            look.act(page.target, LookAct.Scroll(0f, 0.5f)).getOrThrow()
            assertTrue(look.shot(page.target, 400).getOrThrow().width <= 400)
            val note = look.notes.until { it.isNotEmpty() }.first()
            assertTrue(look.notePicture(note.id, 400) is Loaded.Ready)

            // The Mac goes and comes back.
            mac.stop()
            shell.status.until { it is TermStatus.ReadOnly }
            assertTrue(shell.screen.value.has("日本語"))
            mac = FakeMac()
            link.retry()
            shell.status.until { it == TermStatus.Live }
            shell.screen.until { !it.has("日本語") }
            talk.status.until { it is AgentStatus.Working }
            assertEquals(listOf("Couldn’t send the answer: the agent asks something else now."), problems)
            looking.cancel()
            watching.cancel()
        } finally {
            scope.cancel()
            mac.stop()
            folder.deleteRecursively()
        }
    }

    private companion object {
        const val PORT = 47699
        const val SAMPLE_PICTURE = "assets/icon-1024.png"
    }
}
