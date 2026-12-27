package dev.nyx.android.link.real

/** Where NyX listens unless it is told otherwise. */
internal const val DEFAULT_PORT = 47600

/** What is made of an address that somebody typed or a link names. */
internal sealed interface Dial {
    /** [addr] is the `host:port` that the library takes. */
    data class At(val addr: String) : Dial

    /** An address, but not one of Tailscale. */
    data object Elsewhere : Dial

    data object NoAddress : Dial
}

/**
 * Which hosts are dialled: those of a tailnet, by name or address, and nothing else. A name without a dot counts
 * as one, because Tailscale resolves it. With [local] this device and the host of the emulator count too, for the
 * stand-in Mac.
 */
internal class DialRules(private val local: Boolean) {
    /** Takes a name or an IP address, with or without a port. */
    fun read(typed: String): Dial {
        val (host, port) = split(typed.trim()) ?: return Dial.NoAddress
        return if (allows(host)) Dial.At(hostPort(host.lowercase(), port)) else Dial.Elsewhere
    }

    /** Those of [addrs], each a `host:port`, that may be dialled, in their order. */
    fun among(addrs: List<String>): List<String> = addrs.mapNotNull { (read(it) as? Dial.At)?.addr }.distinct()

    private fun allows(host: String): Boolean = when {
        isLocal(host) -> local
        ':' in host -> isTailscaleV6(host)
        looksNumeric(host) -> isTailscaleV4(host)
        '.' in host.removeSuffix(".") -> host.removeSuffix(".").endsWith(".ts.net", ignoreCase = true)
        else -> true
    }
}

/** Whether [addr], a `host:port`, is reached without Tailscale. Only debug builds dial one that is. */
internal fun isLocalAddr(addr: String): Boolean = split(addr)?.let { (host, _) -> isLocal(host) } == true

/** The host of [addr], and its port when it is not the usual one: as somebody would type it. */
internal fun shortAddress(addr: String): String = split(addr)?.let { (host, port) ->
    if (port == DEFAULT_PORT) host else hostPort(host, port)
} ?: addr

internal fun hostOf(addr: String): String = split(addr)?.first ?: addr

internal fun hostPort(host: String, port: Int): String = if (':' in host) "[$host]:$port" else "$host:$port"

/** 100.64.0.0/10. */
internal fun isTailscaleV4(host: String): Boolean {
    val parts = host.split('.')
    // No leading zeros: some resolvers read those as octal, and would dial another address than the one checked.
    val bytes = parts.mapNotNull { part -> part.toIntOrNull()?.takeIf { it in 0..255 && it.toString() == part } }
    return parts.size == 4 && bytes.size == 4 && bytes[0] == 100 && bytes[1] in 64..127
}

/** fd7a:115c:a1e0::/48. */
private fun isTailscaleV6(host: String): Boolean {
    val groups = host.lowercase().split(':')
    return groups.size > 3 && groups[0] == "fd7a" && groups[1] == "115c" && groups[2] == "a1e0" &&
        groups.drop(3).all { group -> group.length <= 4 && group.all { it in HexDigits } }
}

private const val HexDigits = "0123456789abcdef"

private fun isLocal(host: String) = host.lowercase() in setOf("localhost", "127.0.0.1", "::1", "10.0.2.2")

/** Whatever a resolver may take for an IPv4 address, "3232235777" and "0x7f.1" among it. */
private fun looksNumeric(host: String): Boolean = host.removeSuffix(".").split('.').all { part ->
    part.isNotEmpty() && (part.all(Char::isDigit) || part.startsWith("0x", ignoreCase = true))
}

private fun split(text: String): Pair<String, Int>? {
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
    return host to number
}

private fun isHost(text: String): Boolean =
    text.isNotEmpty() && text.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it in ".-_:" }
