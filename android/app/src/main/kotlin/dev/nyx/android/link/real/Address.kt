package dev.nyx.android.link.real

/** Where NyX listens unless it is told otherwise. */
internal const val DEFAULT_PORT = 47600

/**
 * What the user typed, as the `host:port` that the library takes: a name or an IP address, with or without a
 * port. Null when it is no address.
 */
internal fun parseAddress(typed: String): String? {
    val text = typed.trim()
    val (host, port) = when {
        text.startsWith("[") -> {
            val end = text.indexOf(']')
            if (end < 0) return null
            val rest = text.substring(end + 1)
            if (rest.isNotEmpty() && !rest.startsWith(":")) return null
            text.substring(1, end).takeIf { ':' in it } to rest.removePrefix(":").ifEmpty { null }
        }
        // More than one colon and no brackets: an IPv6 address, which leaves no room for a port.
        text.count { it == ':' } > 1 -> text to null
        ':' in text -> text.substringBefore(':') to text.substringAfter(':')
        else -> text to null
    }
    if (host == null || !isHost(host)) return null
    val number = if (port == null) DEFAULT_PORT else port.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
    return hostPort(host, number)
}

internal fun hostPort(host: String, port: Int): String = if (':' in host) "[$host]:$port" else "$host:$port"

internal fun isHost(text: String): Boolean = text.isNotEmpty() && text.all { it.isLetterOrDigit() || it in ".-_:%" }
