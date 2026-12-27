package dev.nyx.android.attach

import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Message
import dev.nyx.android.link.AgentItem.Prompt
import dev.nyx.android.link.Unsent
import dev.nyx.android.words.phoneWords
import kotlin.random.Random
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.flowOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Whatever comes in whatever order, what was sent from here is in view exactly once, or back in the field. A Mac is played
 * by the dice: it takes texts, loses answers, is typed into, lets what waits be taken back, is reached anew, and is started
 * again.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class AnyOrderTest {
    /** A text on its way from this phone, and what the Mac makes of it. */
    private class Mail(val echo: String, val text: String, val run: String)

    private class World(seed: Int) {
        private val dice = Random(seed)
        val log = mutableListOf("seed $seed")
        /** How often NyX was started. */
        private var started = 1

        private var out = outgoing()

        /** All that the agent has, as the Mac knows it. */
        private var items: List<AgentItem> = listOf(Prompt("old", "go on"), Message("m0", "Done."))

        /** As the phone was told it last. */
        private var told = items
        private var ids = 0

        private val loading = ArrayDeque<Mail>()
        private val under = ArrayDeque<Mail>()
        private val answers = ArrayDeque<Pair<Mail, Boolean>>()

        /** The agent has them, and does not say so yet. */
        private val quiet = ArrayDeque<String>()

        /** The texts from here that the agent has or may still get. */
        private val sent = mutableListOf<String>()

        /** They were taken back at the Mac. Until the agent has nothing to do, nothing says so here. */
        private val undone = mutableListOf<String>()

        private fun outgoing(): Outgoing {
            val scope = CoroutineScope(Dispatchers.Unconfined)
            return Outgoing(7, scope, phoneWords(), Attachments(scope, phoneWords(), { ScriptedUploads() }, flowOf(true)), { ScriptedUploads() }, flowOf(false)).also { it.runs("run $started") }
        }

        private fun note(what: String) {
            log += what
        }

        private fun send(text: String) {
            note("send $text")
            under += Mail(out.echoes.add(text), text, "run $started")
            sent += text
        }

        /** With pictures, which are not on the Mac yet. */
        private fun sendWithPictures(text: String) {
            note("send with pictures $text")
            loading += Mail(out.echoes.add(text, state = Echo.State.Waiting), text, "run $started")
            sent += text
        }

        private fun loaded() {
            val mail = loading.removeFirstOrNull() ?: return
            note("loaded ${mail.text}")
            out.echoes.change(mail.echo, Echo.State.Sending)
            under += mail
        }

        private fun arrive() {
            val mail = under.removeFirstOrNull() ?: return
            when (if (away) dice.nextInt(1, 8) else dice.nextInt(8)) {
                0 -> {
                    note("refused ${mail.text}")
                    sent -= mail.text
                    out.giveBack(Unsent(mail.text), mail.echo)
                    // It is in the field, and goes once more from there.
                    val field = out.draft.text
                    out.draft.text = ""
                    field.lines().filter { it.isNotEmpty() }.forEach(::send)
                }
                1 -> {
                    note("lost on the way ${mail.text}")
                    sent -= mail.text
                    lost += mail.text
                    answers += mail to false
                }
                else -> {
                    note("arrived ${mail.text}")
                    quiet += mail.text
                    answers += mail to (dice.nextInt(5) > 0)
                }
            }
        }

        /** Never got to the agent, and the phone does not know that. */
        private val lost = mutableListOf<String>()

        private fun answer() {
            val (mail, comes) = answers.removeFirstOrNull() ?: return
            note("${if (comes) "answer" else "no answer"} ${mail.text}")
            if (comes) out.echoes.change(mail.echo, Echo.State.Sent) else out.giveBack(Unsent(mail.text, "Lost.", run = mail.run), mail.echo)
        }

        private fun changed(text: String) = when (dice.nextInt(5)) {
            0 -> "$text "
            1 -> text.replace(" ", "  ")
            2 -> "@/tmp/nyx/notes.txt\n$text"
            else -> text
        }

        private fun shows() {
            val text = quiet.removeFirstOrNull() ?: return
            note("the Mac shows $text")
            items = items + Prompt("p${++ids}", changed(text), queued = dice.nextBoolean())
        }

        private fun reads() {
            items = items.map { if (it is Prompt && it.queued) it.copy(queued = false) else it }
        }

        private fun type(text: String) {
            note("typed at the Mac $text")
            items = items + Prompt("p${++ids}", text)
        }

        /** Those that came from another phone, which can say the same at the same time. */
        private val others = mutableSetOf<String>()

        private fun anotherPhoneSends(text: String) {
            note("another phone sends $text")
            val id = "p${++ids}"
            others += id
            items = items + Prompt(id, changed(text), queued = dice.nextBoolean())
        }

        private fun takeBackAtTheMac() {
            val last = items.lastOrNull { it is Prompt && it.queued } as? Prompt ?: return
            val text = TEXTS.first { it in last.text.replace("  ", " ") }
            val fromAnother = last.id in others
            // It can stand for the same words from here until those are there.
            if (fromAnother && text in sent + undone) return
            note("taken back at the Mac ${last.text}")
            items = items - last
            if (fromAnother) return
            sent -= text
            undone += text
        }

        private fun says() {
            items = items + Message("m${++ids}", "Step $ids")
        }

        /** The person has the last that may not have been sent back in the field, and sends it again. */
        private fun again() {
            val echo = out.echoes.all.lastOrNull { it.state is Echo.State.Unsure } ?: return
            note("again ${echo.text}")
            if (!lost.remove(echo.text)) extra += echo.text
            out.takeBack(echo.id)
            val text = out.draft.text
            out.draft.text = ""
            send(text)
        }

        /** The person took back what had arrived after all: nobody misses the bubble. */
        private val extra = mutableListOf<String>()

        init {
            tell()
        }

        fun tell() {
            told = items
            look()
        }

        private fun look() {
            val places = placesOf(told, out.echoes.all, out.echoes.places)
            val first = withEchoes(told, out.echoes.all, places, out.echoes.told)
            out.told(out.echoes.tell(told, places))
            assertEquals(story("the same frame"), first, view())
            check()
        }

        fun view() = withEchoes(told, out.echoes.all, out.echoes.places, out.echoes.told)

        private fun check() {
            val rows = view()
            assertEquals(story("no two of one name"), rows.size, rows.map { it.id }.toSet().size)
            assertEquals(story("nothing of the Mac is missing or moved"), told.map { (it as? Prompt)?.text ?: it.id }, rows.take(told.size).map { (it as? Prompt)?.text ?: it.id })
            for (text in TEXTS) {
                fun List<AgentItem>.having() = count { it is Prompt && it.id != "old" && text == plain(it) }
                val seen = rows.having()
                val here = told.having()
                val mine = sent.count { it == text }
                val least = here + (mine - here).coerceAtLeast(0) - extra.count { it == text }
                val most = here + (mine + undone.count { it == text } + lost.count { it == text })
                assertTrue(story("$text is in view $seen times, at least $least"), seen >= least)
                assertTrue(story("$text is in view $seen times, at most $most"), seen <= most)
            }
        }

        private fun plain(prompt: Prompt) = prompt.text.replace("@/tmp/nyx/notes.txt\n", "").replace("  ", " ").trim()

        private fun waits(idle: Boolean) {
            note("four seconds, ${if (idle) "nothing to do" else "at work"}")
            out.settle(told, idle, long = idle && dice.nextBoolean())
            check()
        }

        private var away = false

        /** The system ends the app some time after it was left, and the person comes back to it. */
        private fun ends() {
            note("the app ends")
            val kept = out.echoes.kept()
            away = true
            repeat(dice.nextInt(6)) { if (dice.nextBoolean()) arrive() else shows() }
            // Nobody hears those any more.
            answers.clear()
            under += loading
            loading.clear()
            while (under.isNotEmpty()) {
                val mail = under.removeFirst()
                sent -= mail.text
                lost += mail.text
            }
            away = false
            out = outgoing()
            out.restore("", null, "", said = kept)
            tell()
        }

        /**
         * NyX is started again, and another agent may be in the pane. Whatever the agent before had is no longer to be seen.
         * What had not arrived is beside the field, and nothing of it goes to this agent by itself.
         */
        private fun startsAgain() {
            note("NyX starts again")
            val open = out.echoes.all.filter { it.state is Echo.State.Unsure }.map { it.text }
            val unheard = (under + answers.filter { (_, comes) -> !comes }.map { it.first }).filter { out.echoes[it.echo] != null }
            // The answer that is missing can come before the word of the new run, or after it.
            val (before, after) = unheard.partition { dice.nextBoolean() }
            fun gives(mail: Mail) = out.giveBack(Unsent(mail.text, "Lost.", run = mail.run), mail.echo)
            before.forEach(::gives)
            started++
            out.runs("run $started")
            after.forEach(::gives)
            answers.filter { (_, comes) -> comes }.forEach { (mail, _) -> out.echoes.change(mail.echo, Echo.State.Sent) }
            val aside = out.left?.text.orEmpty().lines().filter { it.isNotEmpty() }
            for (text in TEXTS) {
                val least = (open + unheard.map { it.text }).count { it == text }
                assertEquals(story("$text is beside the field"), least, aside.count { it == text })
            }
            assertEquals(story("nothing of it is in the field of another agent"), "", out.draft.text)
            assertTrue(story("nothing of it still says that it goes"), out.echoes.all.none { it.state is Echo.State.Unsure || it.state == Echo.State.Waiting })
            out.takeLeft()
            out.draft.text = ""
            listOf(loading, under).forEach { it.clear() }
            answers.clear()
            listOf(sent, undone, lost, extra).forEach { it.clear() }
            quiet.clear()
            items = listOf(Prompt("old", "go on"), Message("m${++ids}", "Hello."))
            // The conversation of another agent has none of them, and says so once it was read.
            told = items
            out.settle(told, idle = true, long = true)
            out.echoes.all.forEach { out.takeBack(it.id) }
            out.draft.text = ""
        }

        fun step() {
            when (dice.nextInt(23)) {
                20 -> if (dice.nextInt(3) == 0) startsAgain()
                21, 22 -> anotherPhoneSends(TEXTS.random(dice))
                0, 1, 2 -> send(TEXTS.random(dice))
                3, 4, 5 -> arrive()
                6, 7 -> answer()
                8, 9 -> shows()
                10 -> reads()
                11 -> type(TEXTS.random(dice))
                12 -> says()
                13 -> takeBackAtTheMac()
                14 -> again()
                17 -> sendWithPictures(TEXTS.random(dice))
                18, 19 -> loaded()
                16 -> if (dice.nextInt(4) == 0) ends()
                15 -> waits(idle = quiet.isEmpty() && loading.isEmpty() && under.isEmpty() && answers.isEmpty() && told == items)
            }
            if (dice.nextBoolean()) tell() else look()
        }

        fun end() {
            note("the end")
            while (loading.isNotEmpty()) loaded()
            while (under.isNotEmpty()) arrive()
            while (answers.isNotEmpty()) answer()
            while (quiet.isNotEmpty()) shows()
            reads()
            tell()
            waits(idle = true)
            out.settle(told, idle = true, long = true)
            check()
            assertTrue(story("nothing is on its way for ever"), out.echoes.all.none { it.state !is Echo.State.Unsure })
        }

        private fun story(what: String) = "$what\n${log.joinToString("\n")}\nMac: $told\nhere: ${out.echoes.all.map { "${it.id} ${it.text} ${it.state}" }}\nplaces: ${out.echoes.places}"
    }

    @Test
    fun `a text is in view once, or back in the field, whatever comes when`() {
        repeat(4_000) { seed ->
            val world = World(seed)
            repeat(Random(seed).nextInt(5, 40)) { world.step() }
            world.end()
        }
    }

    private companion object {
        val TEXTS = listOf("go on", "fix test a", "fix test b", "run the linter again please", "what time is it")
    }
}
