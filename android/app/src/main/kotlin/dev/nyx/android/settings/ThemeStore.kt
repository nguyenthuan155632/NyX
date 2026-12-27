package dev.nyx.android.settings

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ThemeChoice(val label: String) {
    System("System"),
    Light("Light"),
    Dark("Dark"),
}

/** Remembers the theme the user chose. */
class ThemeStore(context: Context) {
    private val preferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val _choice = MutableStateFlow(
        ThemeChoice.entries.find { it.name == preferences.getString(KEY, null) } ?: ThemeChoice.System,
    )
    val choice: StateFlow<ThemeChoice> = _choice.asStateFlow()

    fun choose(choice: ThemeChoice) {
        _choice.value = choice
        preferences.edit { putString(KEY, choice.name) }
    }

    private companion object {
        const val KEY = "theme"
    }
}
