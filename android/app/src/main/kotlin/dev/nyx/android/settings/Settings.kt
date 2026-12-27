package dev.nyx.android.settings

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/**
 * Everything the user chose on this phone. Read it from [SettingsStore.settings]; every value has a default, so
 * a setting that was never touched, or that an older version did not know, simply has the value written here.
 */
@Serializable
data class Settings(
    val theme: ThemeChoice = ThemeChoice.System,
    val terminal: TerminalText = TerminalText(),
    val keyRow: KeyRow = KeyRow(),
    val notifications: NotificationChoices = NotificationChoices(),
    /** The BCP 47 tag of the language spoken when typing by voice, such as "en-US". Null follows the phone. */
    val voiceLanguage: String? = null,
    val paneSize: PaneSize = PaneSize.FitPhone,
    /** The user has answered the page that asks to allow notifications, so it does not come up by itself again. */
    val askedToNotify: Boolean = false,
)

enum class ThemeChoice(val label: String) {
    System("Same as phone"),
    Light("Light"),
    Dark("Dark"),
}

/** How the text of a terminal looks. */
@Serializable
data class TerminalText(
    /** In sp, from [Smallest] to [Largest] in steps of [Step]. */
    val size: Float = 12.5f,
    val colours: TerminalColours = TerminalColours.Dark,
    val font: TerminalFont = TerminalFont.JetBrainsMono,
) {
    companion object {
        const val Smallest = 9f
        const val Largest = 20f
        const val Step = 0.5f
    }
}

enum class TerminalColours(val label: String) {
    Dark("Dark"),
    Light("Light"),

    /** Light or dark, whichever the app is. */
    FollowTheme("Follow theme"),
    ;

    fun isDark(appIsDark: Boolean): Boolean = when (this) {
        Dark -> true
        Light -> false
        FollowTheme -> appIsDark
    }
}

enum class TerminalFont(val label: String) {
    JetBrainsMono("JetBrains Mono"),

    /** The font set in NyX on the Mac, when the phone has it. JetBrains Mono when it has not. */
    SameAsMac("Same as on the Mac"),
    RobotoMono("Roboto Mono"),
}

/** The keys above the keyboard. */
@Serializable
data class KeyRow(
    /** In the order they are shown, none of them twice. [keyLines] says how they are laid out. */
    @Serializable(with = KnownKeys::class)
    val keys: List<Key> = Key.Standard,
    /** An arrow key that is held goes on pressing itself. */
    val repeatArrows: Boolean = true,
    /** The phone gives a short buzz for every key. */
    val buzz: Boolean = false,
)

@Serializable
data class NotificationChoices(
    val needsAnswer: Boolean = true,
    val finishes: Boolean = true,
    val stopsWithError: Boolean = true,
    /** A command that ran for more than [LongCommandSeconds] ends. */
    val longCommand: Boolean = false,
    /** Approve, Deny, the choices and the reply. Without them a notification only opens the app. */
    val answerFromNotification: Boolean = true,
    val questionsOnLockScreen: Boolean = false,
) {
    companion object {
        const val LongCommandSeconds = 60L
    }
}

/** What happens to the size of a pane when it is opened on the phone. */
enum class PaneSize(val label: String, val note: String) {
    FitPhone("Fit it to the phone", "The pane gets narrower on the Mac too"),
    KeepMac("Keep the Mac’s size", "Scroll sideways to read long lines"),
}

/** Keeps keys by name and leaves out names this version does not know. */
private object KnownKeys : KSerializer<List<Key>> {
    private val names = ListSerializer(String.serializer())
    override val descriptor = names.descriptor

    override fun serialize(encoder: Encoder, value: List<Key>) = names.serialize(encoder, value.map { it.name })

    override fun deserialize(decoder: Decoder): List<Key> =
        names.deserialize(decoder).mapNotNull { name -> Key.entries.find { it.name == name } }.distinct()
}
