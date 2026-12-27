package dev.nyx.android.findings

import androidx.annotation.StringRes
import dev.nyx.android.R
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Finding.Status
import dev.nyx.android.link.Review
import dev.nyx.android.words.Words

// How findings are sorted, counted and worded. Pure functions: "now" comes in, in Unix seconds, and
// so do the words.

/** What is to be known of a finding at a glance: what became of it, and else whether its lines are still there. */
enum class Standing(@param:StringRes val label: Int) {
    Open(R.string.finding_open),

    /** Somebody said it is repaired, and it still happens. */
    Failed(R.string.finding_failed),
    Assigned(R.string.finding_assigned),
    Acknowledged(R.string.finding_acknowledged),
    Repaired(R.string.finding_repaired),
    Stale(R.string.finding_stale),
    Dismissed(R.string.finding_dismissed),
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
fun filters(reviews: List<Review>, words: Words): List<Pair<Standing?, String>> {
    val counts = reviews.flatMap { it.findings }.groupingBy { it.standing }.eachCount()
    val all = null to words.text(R.string.findings_filter_all, counts.values.sum())
    return listOf(all) + FilterOrder.mapNotNull { standing ->
        val count = counts[standing] ?: if (standing == Standing.Open) 0 else null
        count?.let { standing to words.text(R.string.findings_filter, words.text(standing.label), it) }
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
fun Finding.placeInWords(words: Words): String {
    val lines =
        if (start == end) words.text(R.string.finding_line, start) else words.text(R.string.finding_lines, start, end)
    val folder = path.substringBeforeLast('/', "")
    return if (folder.isEmpty()) lines else words.text(R.string.finding_place, folder, lines)
}

/** "By codex, 12 minutes ago". */
fun reviewNote(review: Review, now: Long, words: Words): String {
    val by = names(review.reviewers, words)
    return when (review.state) {
        Review.State.Running -> words.text(R.string.review_by_running, by)
        Review.State.Stopped -> words.text(R.string.review_by_stopped, by)
        Review.State.Finished -> words.text(R.string.review_by_at, by, ago(review.at, now, words))
    }
}

/** "codex and claude are reviewing". */
fun reviewing(review: Review, words: Words): String =
    words.plural(R.plurals.review_running, review.reviewers.size.coerceAtLeast(1), names(review.reviewers, words))

/** "2 of 5 files read". */
fun progress(review: Review, words: Words): String? {
    val read = review.filesRead ?: return null
    return review.files?.let { words.text(R.string.review_files_of, read, it) }
        ?: words.plural(R.plurals.review_files, read, read)
}

/** "codex read 2 of 5 files. Nothing it found so far is lost." */
fun stoppedNote(review: Review, words: Words): String {
    val who = names(review.reviewers, words)
    val read = review.filesRead
    val files = review.files
    return if (read == null || files == null) {
        words.text(R.string.review_stopped_part, who)
    } else {
        words.text(R.string.review_stopped_files, who, read, files)
    }
}

fun names(names: List<String>, words: Words): String = when (names.size) {
    0 -> words.text(R.string.review_an_agent)
    1 -> names.single()
    else -> words.text(R.string.and, names.dropLast(1).joinToString(), names.last())
}

/** "claude repaired it 3 minutes ago. The old timer is cleared before a new one starts." */
fun repairNote(repair: Finding.Repair, now: Long, words: Words): String =
    listOfNotNull(words.text(R.string.finding_repaired_by, repair.by, ago(repair.at, now, words)), repair.note)
        .joinToString(" ")

fun checkNote(check: Finding.Check, words: Words): String {
    val said = if (check.passed) R.string.finding_check_passed else R.string.finding_check_failed
    return listOfNotNull(words.text(said, check.by), check.note).joinToString(" ")
}

fun ago(at: Long, now: Long, words: Words): String {
    val minutes = ((now - at) / 60).toInt()
    val hours = minutes / 60
    val days = hours / 24
    return when {
        minutes < 1 -> words.text(R.string.ago_now)
        hours < 1 -> words.plural(R.plurals.ago_minutes, minutes, minutes)
        days < 1 -> words.plural(R.plurals.ago_hours, hours, hours)
        days == 1 -> words.text(R.string.ago_yesterday)
        else -> words.plural(R.plurals.ago_days, days, days)
    }
}
