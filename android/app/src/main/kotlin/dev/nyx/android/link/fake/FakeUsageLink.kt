package dev.nyx.android.link.fake

import dev.nyx.android.link.LinkState
import dev.nyx.android.link.NyxLink
import dev.nyx.android.link.ProgramUsage
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink
import dev.nyx.android.link.UsageWindow
import kotlinx.coroutines.delay

/** One agent that told its limits in its status line, until somebody wants to see them anew, and one that is signed out. */
class FakeUsageLink(private val link: NyxLink, private val now: () -> Long = { System.currentTimeMillis() / 1000 }) : UsageLink {
    /** Why the next one is not read. */
    var refusal: String? = null

    /** What is told in the place of the sample. */
    var told: Usage? = null

    /** What was asked for: whether each was to be fresh. */
    val asked = mutableListOf<Boolean>()

    private var account: Long? = null

    override suspend fun usage(fresh: Boolean): Result<Usage> {
        asked += fresh
        delay(FakeLink.CHANGE_MS)
        val why = refusal ?: "the connection was lost".takeIf { link.state.value !is LinkState.Connected }
        refusal = null
        if (why != null) return Result.failure(IllegalStateException("Couldn’t read the usage: $why."))
        if (fresh) account = now()
        return Result.success(told ?: sample())
    }

    private fun sample(): Usage {
        val now = now()
        val claude = ProgramUsage(
            SessionProgram.CLAUDE,
            listOf(
                UsageWindow(5 * HOUR, 12, now + 2 * 3600 + 14 * 60 + 30),
                UsageWindow(7 * DAY, 74, now + 35 * 3600 + 30),
                UsageWindow(7 * DAY, 91, now + 35 * 3600 + 30, label = "Opus", seenAt = (now - 2 * 3600).takeIf { account == null }),
            ),
            if (account == null) ProgramUsage.STATUS else ProgramUsage.ACCOUNT,
            account ?: (now - 3 * 60),
            plan = "max",
        )
        val codex = ProgramUsage(SessionProgram.CODEX, error = "Codex is not signed in on the Mac with a ChatGPT account: run codex login there.")
        return Usage(listOf(claude, codex), now)
    }

    private companion object {
        const val HOUR = 60
        const val DAY = 24 * HOUR
    }
}
