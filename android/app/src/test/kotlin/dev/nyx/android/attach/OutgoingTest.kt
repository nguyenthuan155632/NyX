package dev.nyx.android.attach

import dev.nyx.android.R
import dev.nyx.android.attach.Attached.State
import dev.nyx.android.attach.Outgoing.Stage
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.NotTaken.Why
import dev.nyx.android.link.Run
import dev.nyx.android.link.Unsent
import dev.nyx.android.link.Upload
import dev.nyx.android.words.phoneWords
import java.io.File
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The pictures of a text, from the moment they are picked until the agent has them. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class OutgoingTest {
    private val mac = ScriptedUploads()
    private val online = MutableStateFlow(true)
    private val asked = MutableStateFlow(false)
    private val run = MutableStateFlow(Run(1))

    private fun with(test: suspend TestScope.(Outgoing) -> Unit) = runTest {
        val pictures = Attachments(backgroundScope, phoneWords(), { mac }, online, StandardTestDispatcher(testScheduler))
        test(Outgoing(7, backgroundScope, phoneWords(), pictures, { mac }, asked, run = run))
    }

    private fun TestScope.pass(ms: Long) {
        advanceTimeBy(ms)
        runCurrent()
    }

    private val Outgoing.states get() = pictures.all.value.map { it.state }

    @Test
    fun `a picture is sent as it is added, and says how far it is`() = with { out ->
        out.add(listOf(picture("a")))
        pass(250)
        assertEquals(listOf(State.Sending(0.5f)), out.states)
        pass(300)
        assertEquals(listOf(State.There("a#1")), out.states)
        assertTrue(mac.handed.isEmpty())
    }

    @Test
    fun `sending waits for the pictures, and what arrived is gone from here`() = with { out ->
        var file: File? = null
        out.add(listOf(Source { picture("a").read().also { file = it.file } }, picture("b")))
        out.draft.text = " what is this? "
        pass(50)
        out.send(asks = false)
        pass(1)
        assertEquals(Stage.Uploading, out.stage)
        pass(400)
        assertEquals(Stage.Handing, out.stage)
        pass(200)
        assertEquals(listOf("7 'what is this?' [a#1, b#2]"), mac.handed)
        assertEquals(Stage.Writing, out.stage)
        assertEquals("", out.draft.text)
        assertTrue(out.states.isEmpty())
        assertFalse(file!!.exists())
    }

    @Test
    fun `what is added while the Mac hands it over is for the next text`() = with { out ->
        mac.handMs = 5_000
        out.add(listOf(picture("a")))
        pass(500)
        out.send(asks = false)
        pass(100)
        out.add(listOf(picture("b")))
        pass(6_000)
        assertEquals(listOf("7 '' [a#1]"), mac.handed)
        assertEquals(listOf(State.There("b#2")), out.states)
    }

    @Test
    fun `files and pictures go together, each with what it is`() = with { out ->
        out.add(listOf(picture("a"), document("notes.txt", 2_048)))
        assertEquals(listOf(Upload.Kind.Picture, Upload.Kind.Document), out.pictures.all.value.map { it.kind })
        pass(600)
        val file = out.pictures.all.value.last()
        assertEquals("notes.txt" to 2_048L, file.name to file.size)
        out.send(asks = false)
        pass(400)
        assertEquals(listOf("7 '' [a#1, notes.txt#2]"), mac.handed)
    }

    @Test
    fun `no more than four, and it says so`() = with { out ->
        out.add(List(3) { picture("$it") })
        assertFalse(out.tooMany)
        out.add(List(2) { picture("more $it") })
        assertTrue(out.tooMany)
        assertEquals(4, out.states.size)
        out.remove(out.pictures.all.value.first().id)
        assertFalse(out.tooMany)
    }

    @Test
    fun `a text that waits for the answer does so no longer without its last picture`() = with { out ->
        mac.useFails += Why.MayBeThere
        out.add(listOf(picture("a")))
        out.send(asks = false)
        pass(5_000)
        assertTrue(out.echoes.all.single().state is Echo.State.Unsure)
        out.add(listOf(picture("b")))
        out.draft.text = "and this"
        out.sendAfterAnswer()
        assertEquals(Stage.AfterAnswer, out.stage)
        out.remove(out.free.single().id)
        assertEquals(Stage.Writing, out.stage)
        assertEquals("and this", out.draft.text)
    }

    @Test
    fun `a text that may not have been sent leaves room for four more, and with its own back there are too many`() = with { out ->
        out.add(List(4) { picture("$it") })
        pass(5_000)
        mac.useFails += Why.MayBeThere
        out.draft.text = "look"
        out.send(asks = false)
        pass(5_000)
        val unsure = out.echoes.all.single()
        assertTrue(unsure.state is Echo.State.Unsure)
        out.add(List(5) { picture("more $it") })
        assertTrue(out.tooMany)
        assertEquals(4, out.free.size)
        pass(5_000)
        out.draft.text = "and these"
        out.takeBack(unsure.id)
        assertEquals("look\nand these", out.draft.text)
        assertEquals(8, out.free.size)
        val before = mac.handed.size
        out.send(asks = false)
        pass(5_000)
        assertEquals(before, mac.handed.size)
        assertEquals("Up to 4 pictures and files go with one message.", out.problem?.message)
        assertEquals("look\nand these", out.draft.text)
        assertEquals("nothing is lost", 8, out.free.size)
        out.free.take(4).forEach { out.remove(it.id) }
        out.send(asks = false)
        pass(5_000)
        assertEquals(before + 1, mac.handed.size)
        assertEquals("", out.draft.text)
    }

    @Test
    fun `taking a picture out gives its upload up, and stops what waited for it`() = with { out ->
        out.add(listOf(picture("a")))
        pass(150)
        out.send(asks = false)
        out.remove(out.pictures.all.value.single().id)
        pass(1_000)
        assertEquals(1, mac.givenUp)
        assertTrue(mac.uploads.isEmpty() && mac.handed.isEmpty())
        assertEquals(Stage.Writing, out.stage)
    }

    @Test
    fun `an upload that is cut off begins anew when the Mac is back`() = with { out ->
        mac.uploadFails += Why.Lost
        out.add(listOf(picture("a")))
        out.send(asks = false)
        pass(410)
        online.value = false
        assertEquals(listOf(State.Waiting), out.states)
        pass(60_000)
        assertEquals(listOf(State.Waiting), out.states)
        assertEquals(Note.Waiting, noteOf(out.stage, out.problem, out.pictures.all.value))
        online.value = true
        pass(1_000)
        assertEquals(listOf("7 '' [a#1]"), mac.handed)
    }

    @Test
    fun `a refused upload keeps everything and can be tried again`() = with { out ->
        mac.uploadFails += Why.Off
        out.draft.text = "look"
        out.add(listOf(picture("a")))
        out.send(asks = false)
        pass(1_000)
        assertEquals(listOf(State.Failed("no: Off", Why.Off)), out.states)
        assertEquals(Note.Failed("no: Off", again = true), noteOf(out.stage, out.problem, out.pictures.all.value))
        assertEquals(Stage.Writing, out.stage)
        assertEquals("look", out.draft.text)
        mac.uploadFails += Why.Off
        out.again()
        pass(1_000)
        assertEquals(listOf(State.Failed("no: Off", Why.Off)), out.states)
        out.send(asks = false)
        pass(1_000)
        assertEquals(listOf("7 'look' [a#1]"), mac.handed)
    }

    @Test
    fun `what is no picture says so, and is not tried again`() = with { out ->
        out.add(listOf(Source { throw Unfit("no picture") }))
        pass(10)
        assertEquals(Note.Failed("no picture", again = false), noteOf(out.stage, out.problem, out.pictures.all.value))
    }

    @Test
    fun `a picture the Mac forgot is sent once more by itself, and only once`() = with { out ->
        mac.useFails += Why.Gone
        out.add(listOf(picture("a")))
        out.send(asks = false)
        pass(2_000)
        assertEquals(listOf("a", "a"), mac.uploads)
        assertEquals(listOf("7 '' [a#2]"), mac.handed)

        mac.useFails += listOf(Why.Gone, Why.Gone)
        out.add(listOf(picture("b")))
        out.send(asks = false)
        pass(3_000)
        assertEquals(1, mac.handed.size)
        assertEquals(Problem("no: Gone", Why.Gone), out.problem)
        assertEquals(1, out.states.size)
    }

    @Test
    fun `it may be in the prompt, so nothing is sent again by itself`() = with { out ->
        mac.useFails += Why.MayBeThere
        out.draft.text = "look"
        out.add(listOf(picture("a")))
        out.send(asks = false)
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
        val echo = out.echoes.all.single()
        assertEquals("look" to Echo.State.Unsure("no: MayBeThere"), echo.text to echo.state)
        assertEquals("it stands in the conversation, and not in the field too", "" to emptyList<Attached>(), out.draft.text to out.free)
        assertNull(noteOf(out.stage, out.problem, out.pictures.all.value))
        out.draft.text = "newer"
        out.takeBack(echo.id)
        assertEquals("look\nnewer", out.draft.text)
        assertEquals(1, out.free.size)
        assertTrue(out.echoes.all.isEmpty())
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
    }

    @Test
    fun `what is sent leaves the field at once, and stands in the conversation with its pictures`() = with { out ->
        out.draft.text = " what is this? "
        out.add(listOf(picture("a"), document("notes.txt")))
        out.send(asks = false)
        assertEquals("" to emptyList<Attached>(), out.draft.text to out.free)
        assertEquals("what is this?" to Echo.State.Waiting, out.echoes.all.single().let { it.text to it.state })
        out.draft.text = "the next one"
        pass(3_000)
        assertEquals(listOf("7 'what is this?' [a#1, notes.txt#2]"), mac.handed)
        val echo = out.echoes.all.single()
        assertEquals(Echo.State.Sent, echo.state)
        assertEquals(1 to listOf("notes.txt"), echo.prompt.pictures.size to echo.prompt.files.map { it.name })
        assertEquals("the next one", out.draft.text)
        assertTrue(out.states.isEmpty())
    }

    @Test
    fun `what is stopped or refused goes back into the field with everything`() = with { out ->
        fun send() {
            out.draft.text = "look"
            out.send(asks = false)
            out.draft.text = "newer"
        }
        out.add(listOf(picture("a")))
        send()
        assertEquals("look" to Echo.State.Waiting, out.echoes.all.single().run { text to state })
        out.stop()
        assertEquals("look\nnewer", out.draft.text)
        assertEquals(1 to 0, out.free.size to out.echoes.all.size)
        mac.useFails += Why.Kept
        send()
        pass(5_000)
        assertEquals("look\nnewer", out.draft.text)
        assertEquals(1 to 0, out.free.size to out.echoes.all.size)
        assertEquals(Problem("no: Kept", Why.Kept), out.problem)
        assertTrue(mac.handed.isEmpty())
    }

    @Test
    fun `a text alone goes back when it is refused, and stays where it is when it may have arrived`() = with { out ->
        out.runs("a")
        val (refused, lost, told) = listOf("one", "two", "three").map { out.echoes.add(it) }
        out.giveBack(Unsent("one", run = "a"), refused)
        assertEquals("one", out.draft.text)
        out.giveBack(Unsent("two", "It may have arrived.", run = "a"), lost)
        assertEquals("one", out.draft.text)
        assertEquals(Echo.State.Unsure("It may have arrived."), out.echoes[lost]?.state)
        // The Mac told it before the connection was lost.
        out.echoes.tell(listOf(AgentItem.Prompt("p", "three")), mapOf("p" to told))
        out.giveBack(Unsent("three", "It may have arrived.", run = "a"), told)
        assertEquals("one", out.draft.text)
        // Somebody else may be in the pane now.
        out.runs("b")
        assertEquals("" to Left("two\none", files = false), out.draft.text to out.left)
        assertTrue(out.echoes.all.isEmpty())
    }

    @Test
    fun `a text alone that may have arrived is said over the field until the next one goes`() = with { out ->
        out.doubt("no answer")
        assertEquals(Note.MayBeThere("no answer"), noteOf(out.stage, out.problem, emptyList()))
        out.settled()
        assertNull(noteOf(out.stage, out.problem, emptyList()))
    }

    @Test
    fun `an answer has no room for pictures, and they go after it`() = with { out ->
        asked.value = true
        out.add(listOf(picture("a")))
        out.send(asks = true)
        assertEquals(Note.Asks, noteOf(out.stage, out.problem, out.pictures.all.value))
        out.sendAfterAnswer()
        pass(60_000)
        assertEquals(Stage.AfterAnswer, out.stage)
        assertTrue(mac.handed.isEmpty())
        asked.value = false
        // It asks the next thing before the page knows.
        mac.useFails += Why.Asks
        pass(5_000)
        assertEquals(listOf("7 '' [a#1]"), mac.handed)
        assertNull(out.problem)

        asked.value = true
        out.add(listOf(picture("b")))
        out.sendAfterAnswer()
        out.stop()
        asked.value = false
        pass(5_000)
        assertEquals(1, mac.handed.size)
        assertEquals(1, out.states.size)
    }

    @Test
    fun `a slash alone goes nowhere, also with files and after an answer`() = with { out ->
        asked.value = true
        out.draft.text = "look"
        out.add(listOf(picture("a")))
        out.sendAfterAnswer()
        pass(1_000)
        // It can still be typed while the answer is awaited.
        out.draft.text = "/ "
        asked.value = false
        pass(5_000)
        out.send(asks = false)
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
        assertEquals(Stage.Writing, out.stage)
        assertEquals(Problem(phoneWords().text(R.string.attach_slash_alone), Why.Other), out.problem)
        assertEquals("/ ", out.draft.text)
        assertEquals(1, out.states.size)
        out.draft.text = "/review"
        out.send(asks = false)
        pass(1_000)
        assertEquals(listOf("7 '/review' [a#1]"), mac.handed)
    }

    @Test
    fun `when NyX was started again nothing goes to whoever has the number of the pane now`() = with { out ->
        asked.value = true
        out.draft.text = "look"
        out.add(listOf(picture("a")))
        out.sendAfterAnswer()
        pass(1_000)
        // The Mac is back, and has not said yet what there is.
        run.value = Run(1, sure = false)
        asked.value = false
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
        run.value = Run(2)
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
        assertEquals(Stage.Writing, out.stage)
        assertEquals(Problem(phoneWords().text(R.string.attach_other_agent), Why.Other), out.problem)
        assertEquals("look", out.draft.text)
        assertEquals(1, out.states.size)
        out.send(asks = false)
        pass(1_000)
        assertEquals(listOf("7 'look' [a#1]"), mac.handed)
    }

    @Test
    fun `in another run the files go and the text waits beside the field`() = with { out ->
        out.runs("a")
        out.add(listOf(picture("a")))
        out.draft.text = "look at this"
        pass(500)
        out.runs("a")
        assertNull(out.left)
        out.sendAfterAnswer()
        out.runs("b")
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
        assertTrue(out.states.isEmpty())
        assertEquals("", out.draft.text)
        assertEquals(Note.Restarted(Left("look at this", files = true)), noteOf(out.stage, out.problem, emptyList(), left = out.left))
        out.draft.text = "hello"
        out.takeLeft()
        assertEquals("look at this\nhello", out.draft.text)
        assertNull(out.left)
        pass(5_000)
        assertTrue(mac.handed.isEmpty())
    }

    @Test
    fun `a reply that comes back from an earlier run of NyX is put aside, and one of this run is not`() = with { out ->
        out.runs("b")
        out.draft.text = "newer"
        out.giveBack(Unsent("first", run = "b"))
        assertEquals("first\nnewer" to null, out.draft.text to out.left)
        out.giveBack(Unsent("for the one before", "It may have arrived.", run = "a"))
        assertEquals("first\nnewer" to Left("for the one before", files = false), out.draft.text to out.left)
    }

    @Test
    fun `an answer typed on a notification of an earlier run of NyX is put aside, and one of this run is not`() = with { out ->
        out.runs("b")
        out.keep("now", run = "b", unsure = "It may have arrived.")
        assertEquals("now" to "It may have arrived.", out.draft.text to out.problem?.message)
        out.keep("for the one before", run = "a", unsure = null)
        assertEquals("now" to Left("for the one before", files = false), out.draft.text to out.left)
    }

    @Test
    fun `an answer kept before the Mac says which run it is waits aside when it is another`() = with { out ->
        out.keep("yes", run = "a", unsure = null)
        assertEquals("yes" to null, out.draft.text to out.left)
        out.runs("b")
        assertEquals("" to Left("yes", files = false), out.draft.text to out.left)
    }

    @Test
    fun `what the system kept is for the run it was written in`() = with { out ->
        out.runs("b")
        out.restore("from before", "a", aside = "")
        assertEquals("" to Left("from before", files = false), out.draft.text to out.left)
        val later = Outgoing(8, backgroundScope, phoneWords(), out.pictures, { mac }, asked)
        later.restore("from before", "a", aside = "")
        later.runs("a")
        assertEquals("from before" to null, later.draft.text to later.left)
        later.runs("b")
        assertEquals("" to Left("from before", files = false), later.draft.text to later.left)
    }

    @Test
    fun `an answer that is kept before the page is back takes nothing from what the system kept`() = with { out ->
        val said = listOf(Kept("sent before", emptyList()))
        out.draft.add("from a notification")
        out.restore("half a thought", null, aside = "", said = said)
        assertEquals("half a thought\nfrom a notification", out.draft.text)
        assertEquals(listOf("sent before"), out.echoes.all.map { it.text })
        // The phone is turned: the page has kept all of it by now.
        out.restore(out.draft.text, null, aside = "", said = out.echoes.kept())
        assertEquals("half a thought\nfrom a notification", out.draft.text)
        assertEquals(1, out.echoes.all.size)
        val alone = Outgoing(8, backgroundScope, phoneWords(), out.pictures, { mac }, asked)
        alone.draft.add("from a notification")
        alone.restore("", null, aside = "")
        alone.restore("from a notification", null, aside = "")
        assertEquals("from a notification", alone.draft.text)
    }

    @Test
    fun `what was sent and not told yet comes back with the app, and is known again`() = with { out ->
        val before = List(20) { AgentItem.Prompt("p$it", "go on") }
        out.echoes.tell(before, emptyMap())
        val (first, second) = List(2) { out.echoes.add(listOf("go on", "and test it")[it]) }
        out.giveBack(Unsent("go on", unsure = "Lost.", run = null), first)
        out.echoes.change(second, Echo.State.Sent)
        out.echoes.add("still on its way")
        out.echoes.add("", state = Echo.State.Waiting)
        val kept = out.echoes.kept()
        assertEquals(listOf("go on", "and test it", "still on its way"), kept.map { it.text })

        fun later() = Outgoing(8, backgroundScope, phoneWords(), out.pictures, { mac }, asked)
        val same = later()
        same.restore("next", "a", aside = "", said = kept)
        same.runs("a")
        assertEquals(listOf(Echo.State.Unsure("Lost."), Echo.State.Sent, Echo.State.Unsure("Android closed NyX before the Mac answered.")), same.echoes.all.map { it.state })
        assertEquals("next", same.draft.text)
        // The page is drawn once more, and the app was there all the time.
        same.restore("next", "a", aside = "", said = kept)
        assertEquals(3, same.echoes.all.size)
        same.echoes.tell(before, placesOf(before, same.echoes.all, same.echoes.places))
        assertEquals("the same words from before are not it", 3, same.echoes.all.size)
        val now = before + AgentItem.Prompt("q", "still on its way")
        same.echoes.tell(now, placesOf(now, same.echoes.all, same.echoes.places))
        assertEquals("it did arrive", listOf("go on", "and test it"), same.echoes.all.map { it.text })

        val other = later()
        other.restore("next", "a", aside = "", said = kept)
        other.runs("b")
        assertEquals("" to Left("go on\nstill on its way\nnext", files = false), other.draft.text to other.left)
        assertTrue(other.echoes.all.isEmpty())
    }

    @Test
    fun `an answer that nobody has heard of comes back with the app too`() = with { out ->
        out.echoes.heard(out.echoes.sends("/model"))
        out.echoes.sends("the second one")
        assertTrue("it has no row", out.echoes.all.isEmpty())
        val later = Outgoing(8, backgroundScope, phoneWords(), out.pictures, { mac }, asked)
        later.restore("", null, aside = "", said = out.echoes.kept())
        val echo = later.echoes.all.single()
        assertEquals("the second one" to Echo.State.Unsure("Android closed NyX before the Mac answered."), echo.text to echo.state)
        later.takeBack(echo.id)
        assertEquals("the second one", later.draft.text)
    }

    @Test
    fun `files that went with the app are missed aloud, until the person knows`() = with { out ->
        out.restore("look at this", null, aside = "", files = true)
        assertEquals("look at this", out.draft.text)
        assertEquals(Note.Gone, noteOf(out.stage, out.problem, emptyList(), gone = out.gone))
        // The photo that was being taken meanwhile.
        out.add(listOf(picture("photo")), asked = true)
        assertTrue(out.gone)
        out.add(listOf(picture("a")))
        assertFalse(out.gone)
        // The page comes back, and the app was there all the time.
        out.restore("look at this", null, aside = "", files = true)
        assertFalse(out.gone)
        val later = Outgoing(8, backgroundScope, phoneWords(), Attachments(backgroundScope, phoneWords(), { mac }, online), { mac }, asked)
        later.restore("", null, aside = "", files = true)
        later.knowsGone()
        assertFalse(later.gone)
        later.restore("", null, aside = "from before", files = true)
        assertEquals(Left("from before", files = true), later.left)
    }

    @Test
    fun `after a lost connection to the same run it goes on by itself`() = with { out ->
        out.add(listOf(picture("a")))
        out.send(asks = false)
        run.value = Run(1, sure = false)
        pass(5_000)
        assertEquals(Stage.Uploading, out.stage)
        assertTrue(mac.handed.isEmpty())
        run.value = Run(1)
        pass(1_000)
        assertEquals(1, mac.handed.size)
    }

    @Test
    fun `a path is not pasted into a terminal of the next run`() = with {
        val pictures = Attachments(backgroundScope, phoneWords(), { mac }, online, StandardTestDispatcher(testScheduler))
        val pasting = Pasting(9, backgroundScope, phoneWords(), pictures, run) { mac }
        pasting.send(picture("a"))
        run.value = Run(2)
        pass(2_000)
        assertTrue(mac.handed.isEmpty())
        assertEquals(Why.Other, pasting.problem?.why)
        pasting.again()
        pass(2_000)
        assertEquals(listOf("9 a#1"), mac.handed)
    }

    @Test
    fun `into a terminal goes one picture, whose path is pasted`() = with {
        val pictures = Attachments(backgroundScope, phoneWords(), { mac }, online, StandardTestDispatcher(testScheduler))
        val pasting = Pasting(9, backgroundScope, phoneWords(), pictures) { mac }
        mac.useFails += Why.Gone
        pasting.send(picture("a"))
        pass(2_000)
        assertEquals(listOf("9 a#2"), mac.handed)
        assertTrue(pictures.all.value.isEmpty())

        pasting.send(picture("b"))
        pass(150)
        pasting.send(picture("c"))
        pass(2_000)
        assertEquals("9 c#3", mac.handed.last())

        mac.useFails += Why.Other
        pasting.send(picture("d"))
        pass(2_000)
        assertEquals("no: Other", pasting.problem?.message)
        pasting.again()
        pass(2_000)
        assertEquals("9 d#4", mac.handed.last())
        pasting.send(picture("e"))
        pasting.cancel()
        pass(2_000)
        assertEquals("9 d#4", mac.handed.last())
    }

    @Test
    fun `what a new agent is told first stands there until the Mac tells it, or says that it was not`() = with { out ->
        out.begins("Fix the login")
        out.begins("/review")
        assertEquals(listOf(Echo.State.First, Echo.State.First), out.echoes.all.map { it.state })
        pass(Outgoing.FIRST_MS + 1)
        assertEquals(listOf("Fix the login", "/review"), out.echoes.all.map { it.text })
        assertTrue(out.echoes.all.all { (it.state as Echo.State.Unsure).missed })
        assertTrue("nothing is sent from here", mac.handed.isEmpty())
    }

    @Test
    fun `a first command goes without a word only when something came into the conversation since`() = with { out ->
        out.begins("/model opus")
        out.begins("Fix the login")
        out.echoes.tell(listOf(AgentItem.Message("m", "Done.")), emptyMap())
        pass(Outgoing.FIRST_MS + 1)
        assertEquals(listOf("Fix the login"), out.echoes.all.map { it.text })
    }

    @Test
    fun `in another run a first prompt is given back`() = with { out ->
        out.runs("a")
        out.begins("Fix the login")
        out.runs("b")
        assertTrue(out.echoes.all.isEmpty())
        assertEquals("Fix the login", out.left?.text)
    }
}
