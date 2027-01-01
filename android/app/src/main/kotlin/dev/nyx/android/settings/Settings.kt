package dev.nyx.android.settings

import androidx.annotation.StringRes
import dev.nyx.android.R
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.design.themes.AislePalette
import dev.nyx.android.design.themes.CandlePalette
import dev.nyx.android.design.themes.ClotheslinePalette
import dev.nyx.android.design.themes.FoilPalette
import dev.nyx.android.design.themes.LastWashPalette
import dev.nyx.android.design.themes.LowWaterPalette
import dev.nyx.android.design.themes.MacPalette
import dev.nyx.android.design.themes.RadarPalette
import dev.nyx.android.design.themes.ShiftPalette
import dev.nyx.android.design.themes.TeamsPalette
import dev.nyx.android.design.themes.ThawPalette
import dev.nyx.android.design.themes.TwoInksPalette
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
    /** The display runs at its highest rate while something moves. */
    val smoothScrolling: Boolean = true,
    val terminal: TerminalText = TerminalText(),
    val keyRow: KeyRow = KeyRow(),
    val notifications: NotificationChoices = NotificationChoices(),
    /** The BCP 47 tag of the language spoken when typing by voice, such as "en-US". Null follows the phone. */
    val voiceLanguage: String? = null,
    val paneSize: PaneSize = PaneSize.FitPhone,
    /** The text of the panes it was changed for, the one changed last at the end. */
    val paneTexts: Map<Long, PaneText> = emptyMap(),
    /** The user has answered the page that asks to allow notifications, so it does not come up by itself again. */
    val askedToNotify: Boolean = false,
    val lookRefresh: LookRefresh = LookRefresh.TwoSeconds,
    val pictureSize: PictureSize = PictureSize.Large,
    val newSession: SessionChoice = SessionChoice(),
)

/** What was chosen last for a new session. It is offered again as far as the Mac still has it. */
@Serializable
data class SessionChoice(
    val program: String? = null,
    /** By the program they are for. */
    val options: Map<String, SessionPicks> = emptyMap(),
)

/** In the words of the Mac. Null is as the program has it by itself. */
@Serializable
data class SessionPicks(val model: String? = null, val effort: String? = null, val mode: String? = null)

/** [named] has the colours of a theme that is the same whatever the phone is set to. */
enum class ThemeChoice(@StringRes val label: Int, val named: NyxPalette? = null) {
    System(R.string.settings_same_as_phone),
    Light(R.string.settings_light),
    Dark(R.string.settings_dark),
    LastWash(R.string.settings_theme_last_wash, LastWashPalette),
    Radar(R.string.settings_theme_radar, RadarPalette),
    Aisle(R.string.settings_theme_aisle, AislePalette),
    Clothesline(R.string.settings_theme_clothesline, ClotheslinePalette),
    Foil(R.string.settings_theme_foil, FoilPalette),
    Mac(R.string.settings_theme_mac, MacPalette),
    TwoInks(R.string.settings_theme_two_inks, TwoInksPalette),
    Teams(R.string.settings_theme_teams, TeamsPalette),
    LowWater(R.string.settings_theme_low_water, LowWaterPalette),
    Candle(R.string.settings_theme_candle, CandlePalette),
    Thaw(R.string.settings_theme_thaw, ThawPalette),
    Shift(R.string.settings_theme_shift, ShiftPalette),
    ;

    /** The colours to draw with, on a phone that is set to dark or not. */
    fun palette(phoneIsDark: Boolean): NyxPalette = named ?: NyxPalette.of(if (this == System) phoneIsDark else this == Dark)
}

/** How often there may be a new picture while the user looks at the Mac. */
enum class LookRefresh(@StringRes val label: Int, val everyMs: Long?) {
    OneSecond(R.string.settings_refresh_1, 1_000),
    TwoSeconds(R.string.settings_refresh_2, 2_000),
    FiveSeconds(R.string.settings_refresh_5, 5_000),
    WhenAsked(R.string.settings_refresh_asked, null),
}

/** How large a picture is that goes to the Mac. [longest] is the most pixels of its longest side. */
enum class PictureSize(@StringRes val label: Int, @StringRes val note: Int, val longest: Int) {
    /** As far as the phone can open it: a photo of 48 megapixels has these. */
    Original(R.string.settings_picture_original, R.string.settings_picture_original_note, 8_064),
    Large(R.string.settings_picture_large, R.string.settings_picture_large_note, 2_560),
    Medium(R.string.settings_picture_medium, R.string.settings_picture_medium_note, 1_600),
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

enum class TerminalColours(@StringRes val label: Int) {
    Dark(R.string.settings_dark),
    Light(R.string.settings_light),

    /** Light or dark, whichever the app is. */
    FollowTheme(R.string.settings_follow_theme),
    ;

    /** The colours of [theme] when they are of this kind, so that a named theme keeps its own terminal. */
    fun of(theme: TerminalColors): TerminalColors = when (this) {
        Dark -> if (theme.isDark) theme else TerminalColors.Dark
        Light -> if (theme.isDark) TerminalColors.Light else theme
        FollowTheme -> theme
    }
}

enum class TerminalFont(@StringRes val label: Int) {
    JetBrainsMono(R.string.settings_font_jetbrains),

    /** The font set in NyX on the Mac, when the phone has it. JetBrains Mono when it has not. */
    SameAsMac(R.string.settings_font_mac),
    RobotoMono(R.string.settings_font_roboto),
    NoMarkLeftBehind(R.string.settings_font_no_mark),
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
    /** Something on the Mac shows how far it is, mostly with a picture. */
    val progressPictures: Boolean = true,
    /** Approve, Deny, the choices and the reply. Without them a notification only opens the app. */
    val answerFromNotification: Boolean = true,
    val questionsOnLockScreen: Boolean = false,
) {
    companion object {
        const val LongCommandSeconds = 60L
    }
}

/** How large the text of one pane is, while the pane keeps the size it has on the Mac. */
@Serializable
data class PaneText(
    val mode: Mode = Mode.Readable,
    /** In sp, for [Mode.Free]. */
    val size: Float? = null,
) {
    enum class Mode {
        /** That of the settings. Long lines go on past the edge. */
        Readable,

        /** As small as it takes for all columns to be in view. */
        Fit,

        /** Set with two fingers. */
        Free,
    }
}

/** What happens to the size of a pane when it is opened on the phone. */
enum class PaneSize(@StringRes val label: Int, @StringRes val note: Int) {
    FitPhone(R.string.settings_fit_phone, R.string.settings_fit_phone_note),
    KeepMac(R.string.settings_keep_mac, R.string.settings_keep_mac_note),
}

/** Keeps keys by name and leaves out names this version does not know. */
private object KnownKeys : KSerializer<List<Key>> {
    private val names = ListSerializer(String.serializer())
    override val descriptor = names.descriptor

    override fun serialize(encoder: Encoder, value: List<Key>) = names.serialize(encoder, value.map { it.name })

    override fun deserialize(decoder: Decoder): List<Key> =
        names.deserialize(decoder).mapNotNull { name -> Key.entries.find { it.name == name } }.distinct()
}
