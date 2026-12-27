package dev.nyx.android.changes

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Remembers whether the long lines of a diff wrap or scroll. */
class WrapStore(context: Context) {
    private val preferences = context.getSharedPreferences("diff", Context.MODE_PRIVATE)
    private val _wrap = MutableStateFlow(preferences.getBoolean(KEY, true))
    val wrap: StateFlow<Boolean> = _wrap.asStateFlow()

    fun choose(wrap: Boolean) {
        _wrap.value = wrap
        preferences.edit { putBoolean(KEY, wrap) }
    }

    private companion object {
        const val KEY = "wrap"
    }
}
