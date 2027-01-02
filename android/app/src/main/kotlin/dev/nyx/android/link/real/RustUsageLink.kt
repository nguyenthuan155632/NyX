package dev.nyx.android.link.real

import dev.nyx.android.R
import dev.nyx.android.link.Usage
import dev.nyx.android.link.UsageLink

/** The limits of the agents on a real Mac. */
internal class RustUsageLink(private val wire: Wire) : UsageLink {
    override suspend fun usage(fresh: Boolean): Result<Usage> =
        wire.read<Usage>(wire.words.text(R.string.do_read_the_usage), Request.Usage(fresh), UsageLink.LONGEST_MS).map { all ->
            all.copy(programs = all.programs.map { program -> program.copy(error = program.error?.let(wire.words::sentence)) })
        }
}
