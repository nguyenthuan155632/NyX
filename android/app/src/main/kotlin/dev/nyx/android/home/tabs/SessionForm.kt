package dev.nyx.android.home.tabs

import dev.nyx.android.R
import dev.nyx.android.link.SessionFolder
import dev.nyx.android.link.SessionOptions
import dev.nyx.android.link.SessionProgram
import dev.nyx.android.link.TabOrder
import dev.nyx.android.settings.SessionChoice
import dev.nyx.android.settings.SessionPicks
import dev.nyx.android.words.Words

// What is chosen for a new session, as far as the Mac offers it. Pure functions.

/** Something beside the program that can be chosen from a list. */
enum class Pick { Folder, Model, Effort, Mode }

/** [folder] is null when the one that was chosen is not offered any more, and [program] only when the Mac offers none. */
data class SessionForm(val options: SessionOptions, val folder: SessionFolder?, val program: SessionProgram?, val picks: SessionPicks) {
    /** What is to be asked for this program. */
    val asks: List<Pick>
        get() = listOfNotNull(
            Pick.Folder,
            Pick.Model.takeIf { program?.models.orEmpty().isNotEmpty() },
            Pick.Effort.takeIf { program?.efforts.orEmpty().isNotEmpty() },
            Pick.Mode.takeIf { program?.modes.orEmpty().isNotEmpty() },
        )

    /** What a [pick] can be. */
    fun offers(pick: Pick): List<Offer> = when (pick) {
        Pick.Folder -> foldersInOrder(options.folders).map { it.offer() }
        Pick.Model -> program?.models.orEmpty().map { it.offer() }
        Pick.Effort -> program?.efforts.orEmpty().map { Offer(it, it) }
        Pick.Mode -> program?.modes.orEmpty().map { Offer(it, it) }
    }

    /** What is chosen, as it is sent. Null leaves it to the program. */
    fun chosen(pick: Pick): String? = when (pick) {
        Pick.Folder -> folder?.id
        Pick.Model -> picks.model
        Pick.Effort -> picks.effort
        Pick.Mode -> picks.mode
    }

    /** The same as it is shown, a folder with all of its path. */
    fun shown(pick: Pick, words: Words): String = when (pick) {
        Pick.Folder -> folder?.label ?: words.text(R.string.session_choose_folder)
        else -> offers(pick).find { it.id == chosen(pick) }?.name ?: words.text(R.string.session_unset)
    }

    /** A shell gets no prompt. */
    fun order(window: Long, prompt: String): TabOrder? {
        if (folder == null || program == null) return null
        return TabOrder(window, folder.id, program.program, picks.model, picks.effort, picks.mode, prompt.trim().takeIf { it.isNotEmpty() && !program.isShell })
    }
}

/**
 * What was chosen last, without what the Mac does not offer any more. [folder] is the one that was tapped here, and [at] what the
 * tab that it began from says of its own. When that one is gone there is none: a session must not start where nobody meant it to.
 * With [onlyOpen], as for a Mac that also offers folders that are not open, only an open one is chosen without the person.
 */
fun formOf(options: SessionOptions, last: SessionChoice, folder: String?, at: String?, onlyOpen: Boolean): SessionForm {
    val folders = options.folders
    val program = options.programs.find { it.program == last.program } ?: options.programs.find { !it.isShell } ?: options.programs.firstOrNull()
    val picks = program?.let { last.options[it.program] } ?: SessionPicks()
    return SessionForm(
        options,
        when {
            folder != null -> folders.find { it.id == folder }
            at != null -> folders.find { it.label == at }
            else -> folders.find { it.open || !onlyOpen }
        },
        program,
        SessionPicks(
            picks.model?.takeIf { id -> program?.models.orEmpty().any { it.id == id } },
            picks.effort?.takeIf { it in program?.efforts.orEmpty() },
            picks.mode?.takeIf { it in program?.modes.orEmpty() },
        ),
    )
}

/** With [value] for an option of the program of [form]. The folder is not remembered: it is another one each time. */
fun SessionChoice.with(form: SessionForm, pick: Pick, value: String?): SessionChoice {
    val program = form.program?.program ?: return this
    val picks = when (pick) {
        Pick.Folder -> return this
        Pick.Model -> form.picks.copy(model = value)
        Pick.Effort -> form.picks.copy(effort = value)
        Pick.Mode -> form.picks.copy(mode = value)
    }
    return copy(program = program, options = options + (program to picks))
}

fun SessionProgram.name(words: Words): String = programName(program, words)

/** One that is new has no other name than its own. */
fun programName(program: String, words: Words): String = when (program) {
    SessionProgram.SHELL -> words.text(R.string.session_shell)
    SessionProgram.CLAUDE -> words.text(R.string.session_claude)
    SessionProgram.CODEX -> words.text(R.string.session_codex)
    else -> program
}
