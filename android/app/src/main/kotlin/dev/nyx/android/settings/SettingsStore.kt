package dev.nyx.android.settings

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.io.File
import java.io.IOException

/**
 * Keeps the [Settings] in a small file. It is read once, at once, so the first frame already has the right
 * theme. A change shows in [settings] immediately and is written behind it.
 */
class SettingsStore(
    file: File,
    scope: CoroutineScope,
    private val writing: CoroutineDispatcher = Dispatchers.IO,
    private val fallback: Settings = Settings(),
) {
    private val file = AtomicFile(file)
    private val _settings = MutableStateFlow(read())

    val settings: StateFlow<Settings> = _settings.asStateFlow()

    init {
        // A state flow skips to the newest value, so quick changes (a slider) are written once, not one by one.
        scope.launch {
            _settings.drop(1).collect { withContext(writing) { write(it) } }
        }
    }

    fun update(change: (Settings) -> Settings) = _settings.update(change)

    fun chooseTheme(theme: ThemeChoice) = update { it.copy(theme = theme) }

    fun chooseSmoothScrolling(smooth: Boolean) = update { it.copy(smoothScrolling = smooth) }

    fun changeTerminal(change: (TerminalText) -> TerminalText) = update { it.copy(terminal = change(it.terminal)) }

    fun changeKeyRow(change: (KeyRow) -> KeyRow) = update { it.copy(keyRow = change(it.keyRow)) }

    fun changeNotifications(change: (NotificationChoices) -> NotificationChoices) =
        update { it.copy(notifications = change(it.notifications)) }

    fun chooseVoiceLanguage(tag: String?) = update { it.copy(voiceLanguage = tag) }

    fun choosePaneSize(size: PaneSize) = update { it.copy(paneSize = size) }

    fun choosePaneText(pane: Long, text: PaneText) = update {
        val others = (it.paneTexts - pane).entries.toList().takeLast(MOST_PANES - 1).associate { (id, chosen) -> id to chosen }
        it.copy(paneTexts = others + (pane to text))
    }

    fun chooseLookRefresh(refresh: LookRefresh) = update { it.copy(lookRefresh = refresh) }

    fun choosePictureSize(size: PictureSize) = update { it.copy(pictureSize = size) }

    fun chooseSession(choice: SessionChoice) = update { it.copy(newSession = choice) }

    fun rememberAskedToNotify() = update { it.copy(askedToNotify = true) }

    private fun read(): Settings = try {
        SettingsJson.decodeFromString<Settings>(file.readFully().decodeToString())
    } catch (_: IOException) {
        fallback
    } catch (error: SerializationException) {
        Log.w("NyX", "The settings could not be read, starting with the standard ones", error)
        fallback
    }

    private fun write(settings: Settings) {
        try {
            val out = file.startWrite()
            try {
                out.write(SettingsJson.encodeToString(Settings.serializer(), settings).encodeToByteArray())
                file.finishWrite(out)
            } catch (error: IOException) {
                file.failWrite(out)
                throw error
            }
        } catch (error: IOException) {
            Log.w("NyX", "The settings could not be written", error)
        }
    }

    companion object {
        /** Panes come and go. Those chosen for long ago are forgotten. */
        private const val MOST_PANES = 100

        fun of(context: Context, scope: CoroutineScope) =
            SettingsStore(File(context.filesDir, "settings.json"), scope, fallback = earlierSettings(context))

        /** The first version kept only the theme, in a file of its own kind. */
        private fun earlierSettings(context: Context): Settings {
            val theme = context.getSharedPreferences("settings", Context.MODE_PRIVATE).getString("theme", null)
            return Settings(theme = ThemeChoice.entries.find { it.name == theme } ?: ThemeChoice.System)
        }
    }
}

/** A value of a newer version falls back to its default instead of losing the whole file. */
private val SettingsJson = Json {
    ignoreUnknownKeys = true
    coerceInputValues = true
}
