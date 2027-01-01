package dev.nyx.android.attach

import dev.nyx.android.agent.said
import dev.nyx.android.agent.withoutMarkers
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Prompt

// Which prompt of the Mac is which text that was sent here. Pure functions.

/**
 * The places that the prompts among [items] take: those from [before], and those of [echoes] whose words they have. A text can
 * come back a little changed, so that counts too, but only after the ones that are the same, and only for what the Mac said it
 * has. A prompt that was typed at the Mac meanwhile has other words, and takes no place here. When a text that may not have
 * been sent was said again, the prompt is that of the later one first.
 */
internal fun placesOf(items: List<AgentItem>, echoes: List<Echo>, before: Map<String, String>): Map<String, String> {
    val places = stillThere(before, items)
    val taken = places.values.toSet()
    val free = echoes.filterTo(mutableListOf()) { it.id !in taken && it.state != Echo.State.Waiting }
    free.sortBy { it.state is Echo.State.Unsure }
    if (free.isEmpty()) return places
    val found = places.toMutableMap()
    val begins = free.associate { it.id to it.beginIn(items) }
    for (fits in listOf(::same, ::alike)) {
        items.forEachIndexed { at, item ->
            if (item !is Prompt || item.id in found) return@forEachIndexed
            val echo = free.firstOrNull { at >= begins.getValue(it.id) && fits(it, item) } ?: return@forEachIndexed
            free -= echo
            found[item.id] = echo.id
        }
    }
    return found
}

/** A place goes with its prompt: in another conversation the same id is another one. With no items they are only not read yet. */
private fun stillThere(places: Map<String, String>, items: List<AgentItem>): Map<String, String> {
    if (places.isEmpty() || items.isEmpty()) return places
    val ids = items.mapTo(HashSet()) { it.id }
    return if (places.keys.all { it in ids }) places else places.filterKeys { it in ids }
}

/**
 * The [items] with what was sent here: a prompt keeps the name of the echo it took the place of, so its row stays the same.
 * One that is queued has only the labels of its pictures, so what went with its echo, one of [echoes] or [told], stays.
 */
internal fun withEchoes(items: List<AgentItem>, echoes: List<Echo>, places: Map<String, String>, told: List<Echo> = emptyList()): List<AgentItem> {
    val taken = places.values.toSet()
    fun placed(item: Prompt, id: String): Prompt {
        val sent = if (item.queued) (echoes + told).find { it.id == id }?.prompt else null
        val less = sent != null && (item.pictures.size < sent.pictures.size || item.files.size < sent.files.size)
        return if (less) sent.copy(queued = true) else item.copy(id = id)
    }
    val there = if (places.isEmpty()) items else items.map { item -> if (item is Prompt) places[item.id]?.let { placed(item, it) } ?: item else item }
    return there + echoes.filter { it.id !in taken }.map { it.prompt }
}

/** The prompts that took no place, and came after the first echo that waits for one. While this is the same nothing is new. */
internal fun strangers(items: List<AgentItem>, echoes: List<Echo>, places: Map<String, String>): List<String> {
    val begin = echoes.filter { it.state == Echo.State.Sent }.minOfOrNull { it.beginIn(items) } ?: return emptyList()
    return items.drop(begin).filter { it is Prompt && it.id !in places }.map { it.id }
}

/** The [places], the echoes that are [over], and those that the agent [missed]: the Mac took them, and they came nowhere. */
internal class Settled(val places: Map<String, String>, val over: Set<String>, val missed: Set<String>)

/**
 * What becomes of the [echoes] that the Mac has, but did not tell with words that are known again. One that stands within a
 * longer prompt is over. While the agent works the others wait: what was typed at the Mac meanwhile says nothing of them. Once
 * it is [idle] the oldest gives its place to the first prompt after it. When the conversation is another one, or so much
 * further that nothing from then is left in it, it goes. So does a command, as not every one leaves a trace. Any other was
 * missed when one that was sent after it, as [turns] says of those with a place, was told, or when it has been [long].
 */
internal fun settled(
    items: List<AgentItem>,
    echoes: List<Echo>,
    places: Map<String, String>,
    idle: Boolean,
    long: Boolean = false,
    turns: Map<String, Int> = emptyMap(),
): Settled {
    val found = placesOf(items, echoes, places).toMutableMap()
    val over = mutableSetOf<String>()
    val missed = mutableSetOf<String>()
    val latest = found.values.maxOfOrNull { id -> echoes.find { it.id == id }?.turn ?: turns[id] ?: 0 } ?: 0
    for (echo in echoes.filter { it.state == Echo.State.Sent && it.id !in found.values }) {
        val begin = echo.beginIn(items)
        val other = items.isNotEmpty() && begin == 0 && echo.known.isNotEmpty()
        val after = items.drop(begin).filterIsInstance<Prompt>()
        val next = after.firstOrNull { it.id !in found }
        when {
            after.any { echo.isWithin(it) } -> over += echo.id
            other && items.size >= FAR || idle && other -> over += echo.id
            !idle -> Unit
            next != null -> found[next.id] = echo.id
            echo.text.startsWith("/") -> over += echo.id
            long || echo.turn < latest -> missed += echo.id
        }
    }
    return Settled(found, over, missed)
}

/** Where what is newer than this begins. At the start when nothing is left of what was there before. */
private fun Echo.beginIn(items: List<AgentItem>): Int = items.indexOfLast { it.id in known } + 1

private fun same(echo: Echo, prompt: Prompt): Boolean {
    val sent = plain(echo.text)
    if (sent != plain(prompt.said)) return false
    // A path alone is nothing without it, and so is every other one.
    return sent.isNotEmpty() || echo.text.isBlank() || echo.text.trim() in prompt.text
}

/** Some words were left out or put in, or the Mac tells only the beginning of a long one. */
private fun alike(echo: Echo, prompt: Prompt): Boolean {
    val sent = plain(echo.text)
    val told = plain(prompt.said)
    if (sent.isEmpty() || told.isEmpty()) return false
    if (told.endsWith("…") && told.length > CUT && sent.startsWith(told.dropLast(1).trimEnd())) return true
    // One that was not sent would be lost without a word to another that is much like it.
    if (echo.state != Echo.State.Sent && echo.state != Echo.State.First) return false
    val (few, many) = listOf(sent.words(), told.words()).sortedBy { it.size }
    return few.isNotEmpty() && few.size >= ALIKE * many.size && few.isIn(many)
}

/** Whether these are among [others] in the same order. With another word in the place of one it is another text. */
private fun List<String>.isIn(others: List<String>): Boolean {
    var at = 0
    for (word in others) if (at < size && this[at] == word) at++
    return at == size
}

private fun String.words() = split(NoWord).filter { it.isNotEmpty() }

/** What waited can be put together at the Mac, and sent as one: then its lines are among those of [prompt]. */
private fun Echo.isWithin(prompt: Prompt): Boolean {
    val mine = text.lines().map(::plain).filter { it.isNotEmpty() }
    val all = prompt.said.lines().map(::plain).filter { it.isNotEmpty() }
    return mine.isNotEmpty() && all.size > mine.size && all.windowed(mine.size).any { it == mine }
}

/** Without what an agent or the Mac puts in or takes out: the labels of pictures, lines that are only a path, and spaces. */
private fun plain(text: String): String =
    withoutMarkers(text).lines().filterNot { Path.matches(it.trim()) }.joinToString(" ").trim().replace(Spaces, " ").replace(Shell, "!")

private val Spaces = Regex("""\s+""")
private val Path = Regex("""@\S+|"?/\S+/\S+"?""")
private val NoWord = Regex("""[^\p{L}\p{M}\p{N}]+""")

/** The Mac tells a command for the shell with a space after its mark. */
private val Shell = Regex("^! ")
private const val CUT = 40
private const val ALIKE = 0.6

/** No conversation that has just begun is as long as this. */
private const val FAR = 50
