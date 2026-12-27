package dev.nyx.android.words

import android.content.res.Resources
import androidx.annotation.ArrayRes
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalResources
import dev.nyx.android.R
import dev.nyx.android.link.real.NotDone

/** Where the functions that choose words get them from. They stay free of Android and can be tested by themselves. */
interface Words {
    fun text(@StringRes id: Int, vararg values: Any): String

    /** The form for [count]. A text that shows the count needs it among the [values] too. */
    fun plural(@PluralsRes id: Int, count: Int, vararg values: Any): String

    fun list(@ArrayRes id: Int): List<String>
}

/** Something to say, chosen where the words are not at hand, as in a view model. */
fun interface Phrase {
    fun text(words: Words): String
}

class ResourceWords(private val resources: Resources) : Words {
    override fun text(id: Int, vararg values: Any): String = resources.getString(id, *values)

    override fun plural(id: Int, count: Int, vararg values: Any): String =
        resources.getQuantityString(id, count, *values)

    override fun list(id: Int): List<String> = resources.getStringArray(id).asList()
}

/** The words of the app in the language of the phone. */
@Composable
fun rememberWords(): Words {
    val resources = LocalResources.current
    return remember(resources, LocalConfiguration.current) { ResourceWords(resources) }
}

/** Why the Mac did not do what it was asked: what it said, if it said something. */
fun notDone(error: Throwable) = Phrase { error.message ?: it.text(R.string.mac_could_not) }

/** The same, and [unsure] behind it when no answer came: then the Mac may have done it. */
fun notDone(error: Throwable, @StringRes unsure: Int) = Phrase { words ->
    val why = notDone(error).text(words)
    if ((error as? NotDone)?.unsure == true) "$why ${words.text(unsure)}" else why
}

/** For what goes to an agent, which would do it twice. */
fun notSent(error: Throwable) = notDone(error, R.string.agent_may_have_it)
