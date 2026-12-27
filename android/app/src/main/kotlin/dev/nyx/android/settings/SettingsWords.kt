package dev.nyx.android.settings

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.MacInfo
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

fun macLine(status: MacStatus, now: Long, zone: ZoneId = ZoneId.systemDefault()): String = when (status) {
    MacStatus.None -> "None paired yet"
    is MacStatus.Connecting -> "Connecting"
    is MacStatus.Connected -> when (status.route) {
        MacInfo.Route.Tailscale -> "Connected through Tailscale"
        MacInfo.Route.LocalNetwork -> "Connected on this network"
        null -> "Connected"
    }
    is MacStatus.Offline ->
        if (status.since == null) "Offline" else "Offline since ${moment(status.since, now, zone)}"
}

/** "14:32" today, "26 December, 14:32" on another day. */
fun moment(seconds: Long, now: Long, zone: ZoneId = ZoneId.systemDefault()): String {
    val at = Instant.ofEpochSecond(seconds).atZone(zone)
    val today = Instant.ofEpochSecond(now).atZone(zone).toLocalDate()
    return at.format(if (at.toLocalDate() == today) Clock else DayAndClock)
}

fun day(seconds: Long, zone: ZoneId = ZoneId.systemDefault()): String =
    Instant.ofEpochSecond(seconds).atZone(zone).format(Day)

private val Clock = DateTimeFormatter.ofPattern("HH:mm", Locale.ENGLISH)
private val DayAndClock = DateTimeFormatter.ofPattern("d MMMM, HH:mm", Locale.ENGLISH)
private val Day = DateTimeFormatter.ofPattern("d MMMM yyyy", Locale.ENGLISH)

fun terminalLine(text: TerminalText): String {
    val colours = when (text.colours) {
        TerminalColours.FollowTheme -> "follows the theme"
        else -> text.colours.label.lowercase()
    }
    return "${text.font.label}, ${points(text.size)}, $colours"
}

/** "12.5 pt", "13 pt". */
fun points(size: Float): String = (if (size % 1f == 0f) "${size.toInt()}" else "$size") + " pt"

fun keyRowLine(row: KeyRow): String = if (row.keys.size == 1) "1 key" else "${row.keys.size} keys"

fun notificationsLine(choices: NotificationChoices, allowed: Boolean): String {
    val done = choices.finishes || choices.stopsWithError || choices.longCommand
    return when {
        !allowed -> "Not allowed on this phone"
        choices.needsAnswer && done -> "Answers and finished work"
        choices.needsAnswer -> "Answers only"
        done -> "Finished work only"
        else -> "Off"
    }
}

/** What fits beside each other on a terminal [width] dp wide. Both fonts are 0.6 em wide. */
fun columns(width: Float, size: Float, fontScale: Float = 1f): Int =
    ((width - 2 * TerminalSideDp) / (size * fontScale * 0.6f)).toInt().coerceAtLeast(1)

/** What the terminal leaves free at each side. */
const val TerminalSideDp = 14
