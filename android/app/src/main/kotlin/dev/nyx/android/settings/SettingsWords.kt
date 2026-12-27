package dev.nyx.android.settings

import dev.nyx.android.R
import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
import dev.nyx.android.words.Words
import dev.nyx.android.words.clockTime
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

// The words and states the settings derive from what is stored and what the link tells. Pure functions.

/** The Mac as the settings speak of it. */
sealed interface MacStatus {
    data object None : MacStatus
    data class Connecting(val name: String) : MacStatus
    data class Connected(val name: String, val route: MacInfo.Route?) : MacStatus
    data class Offline(val name: String, val since: Long?) : MacStatus
}

/** A link that dropped is coming back for this long, and offline after it. */
const val ConnectingSeconds = 30L

/** [triedAt] is when the user last asked to try again. Times are in Unix seconds. */
fun macStatus(link: LinkState, info: MacInfo?, now: Long, triedAt: Long? = null): MacStatus = when (link) {
    is LinkState.Connected -> MacStatus.Connected(link.macName, info?.route)
    is LinkState.JustPaired -> MacStatus.Connected(link.macName, info?.route)
    is LinkState.Reconnecting -> {
        val began = maxOf(info?.lastSeen ?: 0, triedAt ?: 0)
        if (now - began < ConnectingSeconds) {
            MacStatus.Connecting(link.macName)
        } else {
            MacStatus.Offline(link.macName, info?.lastSeen)
        }
    }
    // Still paired, but nothing can be asked of it. Home says what to do.
    is LinkState.VersionMismatch -> MacStatus.Offline(link.macName, info?.lastSeen)
    is LinkState.NotKnown -> MacStatus.Offline(link.macName, info?.lastSeen)
    else -> MacStatus.None
}

fun macLine(status: MacStatus, now: Long, words: Words, hours24: Boolean, zone: ZoneId = ZoneId.systemDefault()): String = when (status) {
    MacStatus.None -> words.text(R.string.settings_mac_none)
    is MacStatus.Connecting -> words.text(R.string.settings_mac_connecting)
    is MacStatus.Connected -> when (status.route) {
        MacInfo.Route.Tailscale -> words.text(R.string.settings_mac_tailscale)
        MacInfo.Route.LocalNetwork -> words.text(R.string.settings_mac_network)
        null -> words.text(R.string.settings_mac_connected)
    }
    is MacStatus.Offline ->
        if (status.since == null) words.text(R.string.settings_mac_offline) else words.text(R.string.settings_mac_offline_since, moment(status.since, now, hours24, zone))
}

/** "14:32" today, "26 December, 14:32" on another day. */
fun moment(seconds: Long, now: Long, hours24: Boolean, zone: ZoneId = ZoneId.systemDefault()): String {
    val at = Instant.ofEpochSecond(seconds).atZone(zone)
    val today = Instant.ofEpochSecond(now).atZone(zone).toLocalDate()
    val time = clockTime(seconds, zone, hours24)
    return if (at.toLocalDate() == today) time else "${at.format(DayAlone)}, $time"
}

fun day(seconds: Long, zone: ZoneId = ZoneId.systemDefault()): String =
    Instant.ofEpochSecond(seconds).atZone(zone).format(Day)

private val DayAlone = DateTimeFormatter.ofPattern("d MMMM", Locale.ENGLISH)
private val Day = DateTimeFormatter.ofPattern("d MMMM yyyy", Locale.ENGLISH)

fun terminalLine(text: TerminalText, words: Words): String {
    val colours = when (text.colours) {
        TerminalColours.FollowTheme -> words.text(R.string.settings_follows_theme)
        else -> words.text(text.colours.label).lowercase()
    }
    return words.text(R.string.settings_terminal_line, words.text(text.font.label), points(text.size, words), colours)
}

/** "12.5 pt", "13 pt". */
fun points(size: Float, words: Words): String =
    words.text(R.string.settings_points, if (size % 1f == 0f) "${size.toInt()}" else "$size")

fun keyRowLine(row: KeyRow, words: Words): String =
    words.plural(R.plurals.settings_keys, row.keys.size, row.keys.size)

fun notificationsLine(choices: NotificationChoices, allowed: Boolean, words: Words): String {
    val done = choices.finishes || choices.stopsWithError || choices.longCommand
    return when {
        !allowed -> words.text(R.string.settings_notify_not_allowed)
        choices.needsAnswer && done -> words.text(R.string.settings_notify_all)
        choices.needsAnswer -> words.text(R.string.settings_notify_answers)
        done -> words.text(R.string.settings_notify_finished)
        choices.progressPictures -> words.text(R.string.settings_notify_pictures)
        else -> words.text(R.string.settings_notify_off)
    }
}

/** What fits beside each other on a terminal [width] dp wide. All the fonts are 0.6 em wide. */
fun columns(width: Float, size: Float, fontScale: Float = 1f): Int =
    ((width - 2 * TerminalSideDp) / (size * fontScale * 0.6f)).toInt().coerceAtLeast(1)

/** What the terminal leaves free at each side. */
const val TerminalSideDp = 14
