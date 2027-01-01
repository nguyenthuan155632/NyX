package dev.nyx.android.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import dev.nyx.android.AppContainer
import dev.nyx.android.link.Feature
import dev.nyx.android.link.LinkState
import dev.nyx.android.look.RefreshSheet
import dev.nyx.android.main.SettingsRoute
import dev.nyx.android.main.backFrom
import dev.nyx.android.main.currentTime
import dev.nyx.android.main.from
import dev.nyx.android.notify.rememberNotificationAccess
import dev.nyx.android.projects.ProjectsScreen
import dev.nyx.android.projects.projectsModel
import dev.nyx.android.words.rememberWords
import java.util.Locale
import kotlinx.serialization.Serializable

@Serializable
data object TerminalTextRoute

@Serializable
data object KeyRowRoute

@Serializable
data object NotificationChoicesRoute

@Serializable
data object PairedMacRoute

@Serializable
data object VoiceLanguageRoute

@Serializable
data object ProjectsRoute

/** The settings and every page they lead to. */
fun NavGraphBuilder.settingsPages(nav: NavHostController, container: AppContainer, macName: String, bottom: Dp) {
    val store = container.settings

    composable<SettingsRoute> { entry -> SettingsHome(nav, entry, container, bottom) }
    composable<TerminalTextRoute> { entry ->
        val back = nav.backFrom(entry)
        val settings by store.settings.collectAsStateWithLifecycle()
        TerminalTextScreen(settings.terminal, bottom, back, store::changeTerminal)
    }
    composable<KeyRowRoute> { entry ->
        val back = nav.backFrom(entry)
        val settings by store.settings.collectAsStateWithLifecycle()
        KeyRowScreen(settings.keyRow, bottom, back, store::changeKeyRow)
    }
    composable<NotificationChoicesRoute> { entry ->
        val back = nav.backFrom(entry)
        val settings by store.settings.collectAsStateWithLifecycle()
        val access = rememberNotificationAccess()
        NotificationChoicesScreen(
            settings.notifications,
            access.allowed,
            bottom,
            back,
            onAllow = access.ask,
            onChange = store::changeNotifications,
        )
    }
    composable<PairedMacRoute> { entry ->
        val back = nav.backFrom(entry)
        val settings by store.settings.collectAsStateWithLifecycle()
        val link by container.link.state.collectAsStateWithLifecycle()
        val info by container.link.mac.collectAsStateWithLifecycle()
        val sample by container.link.sample.collectAsStateWithLifecycle()
        val now = currentTime(link)
        PairedMacScreen(
            macName,
            info,
            macStatus(link, info, now),
            // NyX on a Mac leaves the size of a pane to its windows.
            settings.paneSize.takeIf { sample != null },
            now,
            bottom,
            back,
            store::choosePaneSize,
            onUnpair = container.link::unpair,
        )
    }
    composable<ProjectsRoute> { entry ->
        val back = nav.backFrom(entry)
        val link by container.link.state.collectAsStateWithLifecycle()
        val sample by container.link.sample.collectAsStateWithLifecycle()
        ProjectsScreen(projectsModel(container, sample != null), link is LinkState.Connected, bottom, back)
    }
    composable<VoiceLanguageRoute> { entry ->
        val back = nav.backFrom(entry)
        val settings by store.settings.collectAsStateWithLifecycle()
        val offer by container.voices.offer.collectAsStateWithLifecycle()
        LaunchedEffect(Unit) { container.voices.refresh() }
        VoiceLanguageScreen(
            settings.voiceLanguage,
            phoneLanguage(),
            offer,
            bottom,
            back,
            store::chooseVoiceLanguage,
            container.voices::download,
        )
    }
}

@Composable
private fun SettingsHome(nav: NavHostController, entry: NavBackStackEntry, container: AppContainer, bottom: Dp) {
    fun open(page: Any) = nav.from(entry) { nav.navigate(page) }
    val settings by container.settings.settings.collectAsStateWithLifecycle()
    val link by container.link.state.collectAsStateWithLifecycle()
    val info by container.link.mac.collectAsStateWithLifecycle()
    val offer by container.voices.offer.collectAsStateWithLifecycle()
    val access = rememberNotificationAccess()
    var triedAt by rememberSaveable { mutableStateOf<Long?>(null) }
    var choosingTheme by rememberSaveable { mutableStateOf(false) }
    var choosingRefresh by rememberSaveable { mutableStateOf(false) }
    var choosingSize by rememberSaveable { mutableStateOf(false) }
    val features by container.link.features.collectAsStateWithLifecycle()
    var anotherMac by rememberSaveable { mutableStateOf(false) }
    val now = currentTime(link to triedAt)
    val mac = macStatus(link, info, now, triedAt)
    val voice = voiceStatus(settings.voiceLanguage, phoneLanguage(), offer, rememberWords())
    LaunchedEffect(Unit) { container.voices.refresh() }

    SettingsScreen(
        mac,
        settings,
        voice,
        access.allowed,
        now,
        bottom,
        SettingsActions(
            openMac = { open(PairedMacRoute) },
            pair = { anotherMac = true },
            retry = {
                triedAt = System.currentTimeMillis() / 1000
                container.link.retry()
            },
            theme = { choosingTheme = true },
            smoothScrolling = container.settings::chooseSmoothScrolling,
            terminalText = { open(TerminalTextRoute) },
            keyRow = { open(KeyRowRoute) },
            notifications = { open(NotificationChoicesRoute) },
            voiceLanguage = { open(VoiceLanguageRoute) },
            useEnglish = { container.settings.chooseVoiceLanguage(englishTag(offer)) },
            downloadVoice = { container.voices.download(downloadTag(voice.tag, offer)) },
            lookRefresh = { choosingRefresh = true },
            pictureSize = { choosingSize = true }.takeIf { Feature.Uploads in features.orEmpty() },
            projects = { open(ProjectsRoute) }.takeIf { Feature.Workspaces in features.orEmpty() },
        ),
    )
    if (choosingTheme) {
        ThemeSheet(settings.theme, container.settings::chooseTheme, onDismiss = { choosingTheme = false })
    }
    if (choosingRefresh) {
        RefreshSheet(settings.lookRefresh, container.settings::chooseLookRefresh, onDismiss = { choosingRefresh = false })
    }
    if (choosingSize) {
        PictureSizeSheet(settings.pictureSize, container.settings::choosePictureSize, onDismiss = { choosingSize = false })
    }
    if (anotherMac && mac is MacStatus.Connected) {
        OneMacSheet(mac.name, onOpenMac = { open(PairedMacRoute) }, onDismiss = { anotherMac = false })
    }
}

@Composable
private fun phoneLanguage(): String = remember(LocalConfiguration.current) { languageNow() }

/** Of the phone: the page itself counts in English. */
private fun languageNow() = Locale.getDefault().toLanguageTag()
