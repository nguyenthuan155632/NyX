package dev.nyx.android.terminal

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class TerminalColors(val label: String) {
    LikeTheApp("Like the app"),
    AlwaysDark("Always dark"),
}

/** What the user can choose about the terminal. */
data class TerminalSettings(
    /** The extra keys above the keyboard, in reading order. A phone shows them in rows of seven. */
    val keys: List<ExtraKey> = ExtraKey.Default,
    val textSize: Float = TextSizes.DEFAULT,
    val colors: TerminalColors = TerminalColors.LikeTheApp,
)

/** Remembers the [TerminalSettings]. */
class TerminalStore(context: Context) {
    private val preferences = context.getSharedPreferences("terminal", Context.MODE_PRIVATE)
    private val _settings = MutableStateFlow(read())
    val settings: StateFlow<TerminalSettings> = _settings.asStateFlow()

    fun change(edit: (TerminalSettings) -> TerminalSettings) {
        val new = edit(_settings.value)
        _settings.value = new
        preferences.edit {
            putString(KEYS, new.keys.joinToString(",") { it.id })
            putFloat(SIZE, new.textSize)
            putString(COLORS, new.colors.name)
        }
    }

    private fun read() = TerminalSettings(
        keys = preferences.getString(KEYS, null)?.let(ExtraKey::parse) ?: ExtraKey.Default,
        textSize = TextSizes.snap(preferences.getFloat(SIZE, TextSizes.DEFAULT)),
        colors = TerminalColors.entries.find { it.name == preferences.getString(COLORS, null) }
            ?: TerminalColors.LikeTheApp,
    )

    private companion object {
        const val KEYS = "keys"
        const val SIZE = "textSize"
        const val COLORS = "colors"
    }
}
