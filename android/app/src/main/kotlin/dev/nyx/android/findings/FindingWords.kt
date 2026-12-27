package dev.nyx.android.findings

import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Status
import dev.nyx.android.link.Review
import dev.nyx.android.words.plural

// How findings are sorted, counted and worded. Pure functions: "now" comes in, in Unix seconds.

/** What is to be known of a finding at a glance: what became of it, and else whether its lines are still there. */
enum class Standing(val label: String) {
    Open("Open"),

    /** Somebody said it is repaired, and it still happens. */
    Failed("Still happens"),
    Assigned("Assigned"),
    Acknowledged("Acknowledged"),
    Repaired("Repaired"),
    Stale("Stale"),
    Dismissed("Dismissed"),
    ;

    /** Nothing has to be done about it now, so it is dim in the list. */
    val isQuiet: Boolean get() = this == Repaired || this == Stale || this == Dismissed
}

val Finding.standing: Standing
    get() = when {
        status == Status.Dismissed -> Standing.Dismissed
        status == Status.Resolved -> if (check?.passed == false) Standing.Failed else Standing.Repaired
        stale -> Standing.Stale
        status == Status.Acknowledged -> Standing.Acknowledged
        status == Status.Assigned -> Standing.Assigned
        else -> Standing.Open
    }

/** As NyX on the Mac counts what is left: all but the dismissed and the resolved ones. */
val Finding.isLeft: Boolean get() = standing != Standing.Dismissed && standing != Standing.Repaired

/** The number on the destination in the bar. */
fun findingsLeft(reviews: List<Review>): Int = reviews.sumOf { review -> review.findings.count { it.isLeft } }

/** The worst first. Those that are as bad stay in the order they came. */
fun Review.sorted(): List<Finding> = findings.sortedBy { it.severity }

/** Null as a filter shows all. The ones that nothing has are left out. */
fun filters(reviews: List<Review>): List<Pair<Standing?, String>> {
    val counts = reviews.flatMap { it.findings }.groupingBy { it.standing }.eachCount()
    val all = null to "All ${counts.values.sum()}"
    return listOf(all) + FilterOrder.mapNotNull { standing ->
        val count = counts[standing] ?: if (standing == Standing.Open) 0 else null
        count?.let { standing to "${standing.label} $it" }
    }
}

private val FilterOrder = listOf(
    Standing.Open,
    Standing.Failed,
    Standing.Assigned,
    Standing.Acknowledged,
    Standing.Repaired,
    Standing.Stale,
    Standing.Dismissed,
)

/** The reviews with the findings that [filter] takes, without those that are left with none. */
fun filtered(reviews: List<Review>, filter: Standing?): List<Review> = reviews
    .map { review -> review.copy(findings = review.sorted().filter { filter == null || it.standing == filter }) }
    .filter { it.findings.isNotEmpty() }

/** "src/auth/timeout.ts:29-32". */
val Finding.place: String get() = if (start == end) "$path:$start" else "$path:$start-$end"

val Finding.fileName: String get() = path.substringAfterLast('/')

/** "src/auth/, lines 29 to 32". */
val Finding.placeInWords: String
    get() {
        val folder = path.substringBeforeLast('/', "").let { if (it.isEmpty()) "" else "$it/, " }
        return folder + if (start == end) "line $start" else "lines $start to $end"
    }

/** "By codex, 12 minutes ago". */
fun reviewNote(review: Review, now: Long): String {
    val by = "By ${names(review.reviewers)}"
    return when (review.state) {
        Review.State.Running -> "$by, still reviewing"
        Review.State.Stopped -> "$by, stopped early"
        Review.State.Finished -> "$by, ${ago(review.at, now)}"
    }
}

/** "2 of 5 files read". */
fun progress(review: Review): String? {
    val read = review.filesRead ?: return null
    return review.files?.let { "$read of ${it} files read" } ?: "$read ${plural(read, "file", "files")} read"
}

/** "codex read 2 of 5 files. Nothing it found so far is lost." */
fun stoppedNote(review: Review): String {
    val read = review.filesRead?.let { read -> review.files?.let { "$read of $it files" } } ?: "only a part"
    return "${names(review.reviewers)} read $read. Nothing it found so far is lost."
}

fun names(names: List<String>): String = when (names.size) {
    0 -> "an agent"
    1 -> names.single()
    else -> names.dropLast(1).joinToString() + " and " + names.last()
}

/** "claude repaired it 3 minutes ago. The old timer is cleared before a new one starts." */
fun repairNote(repair: Finding.Repair, now: Long): String =
    listOfNotNull("${repair.by} repaired it ${ago(repair.at, now)}.", repair.note).joinToString(" ")

fun checkNote(check: Finding.Check): String {
    val said = if (check.passed) "checked it, and it is gone." else "checked it, and it still happens."
    return listOfNotNull("${check.by} $said", check.note).joinToString(" ")
}

fun ago(at: Long, now: Long): String {
    val minutes = ((now - at) / 60).toInt()
    val hours = minutes / 60
    val days = hours / 24
    return when {
        minutes < 1 -> "just now"
        hours < 1 -> "$minutes ${plural(minutes, "minute", "minutes")} ago"
        days < 1 -> "$hours ${plural(hours, "hour", "hours")} ago"
        days == 1 -> "yesterday"
        else -> "$days days ago"
    }
}
