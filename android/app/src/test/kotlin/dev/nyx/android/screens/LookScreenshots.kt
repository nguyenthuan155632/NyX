package dev.nyx.android.screens

import android.graphics.BitmapFactory
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.Dp
import dev.nyx.android.agent.pictures.PictureStore
import dev.nyx.android.agent.pictures.Shot
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.LookTarget.Kind
import dev.nyx.android.link.PhoneNote
import dev.nyx.android.link.fake.FakeLink
import dev.nyx.android.link.fake.FakeLookLink
import dev.nyx.android.link.fake.SampleWorkspace
import dev.nyx.android.look.Check
import dev.nyx.android.look.LookActions
import dev.nyx.android.look.LookListPage
import dev.nyx.android.look.LookPage
import dev.nyx.android.look.LookState
import dev.nyx.android.look.LookView
import dev.nyx.android.look.NotesActions
import dev.nyx.android.look.NotesPage
import dev.nyx.android.look.TargetSheet
import dev.nyx.android.look.shot
import dev.nyx.android.main.MainFrame
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

private const val NOW = 1_800_000_000_000L

@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class LookScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private val scope = CoroutineScope(Job() + Dispatchers.Unconfined)
    private val mac = FakeLink(scope) { NOW / 1000 }.apply { show(FakeLink.Scene.NothingWaiting) }

    /** The page began to load long ago. */
    private var clock = NOW - 60_000
    private val look = FakeLookLink(scope, mac, Dispatchers.Unconfined) { clock }.also { clock = NOW }
    private val workspace = SampleWorkspace.quiet(NOW / 1000)
    private val offers: List<LookOffer> = runBlocking { look.targets().getOrThrow() }

    private val page = LookTarget(Kind.Pane, SampleWorkspace.WEB_PAGE)
    private val screen = LookTarget(Kind.Screen, FakeLookLink.SCREEN)

    @After
    fun stop() = scope.cancel()

    private fun seen(target: LookTarget): LookState {
        val shot: LookShot = runBlocking { look.shot(target, 1600).getOrThrow() }
        val bytes = shot.picture.bytes
        val picture = BitmapFactory.decodeByteArray(bytes, 0, bytes.size).asImageBitmap()
        return LookState(picture, shot.picture, NOW - 3_000, loading = false, live = true)
    }

    private fun show(name: String, status: Int = 36, keyboard: Int = 0, content: @Composable (Dp) -> Unit) {
        compose.show(theme == "dark", status = status, keyboard = keyboard) { MainFrame(null, 0, {}) { content(it) } }
        compose.mainClock.advanceTimeBy(600)
        capture("$name-$theme")
    }

    private fun page(name: String, state: LookState, title: String = "Checkout", isPage: Boolean = true, status: Int = 36, keyboard: Int = 0, online: Boolean = true) =
        show(name, status, keyboard) { bottom -> LookPage(LookView(title, isPage, state, NOW, online), bottom, LookActions(back = {})) }

    @Test
    fun aPage() = page("look-page", seen(page).copy(loading = true))

    @Test
    fun aPageWithTheKeyboard() = page("look-page-keyboard", seen(page), keyboard = 300)

    @Test
    fun aPageThatRefuses() = page("look-page-not-done", seen(page).copy(notDone = "This page is private."))

    @Test
    fun aPageThatWasChecked() = page("look-page-checked", seen(page).copy(check = Check.Same(NOW - 1_000)))

    @Test
    fun aPageThatIsChecked() = page("look-page-checking", seen(page).copy(check = Check.Asking))

    @Test
    fun aPageWithoutAnAnswer() = page("look-page-no-answer", seen(page).copy(check = Check.Failed(NOW - 1_000, null)))

    @Test
    fun theScreen() = page("look-screen", seen(screen), "Built-in display", isPage = false)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun theScreenInLandscape() = page("look-screen-landscape", seen(screen), "Built-in display", isPage = false, status = 0)

    @Test
    @Config(qualifiers = PHONE_LANDSCAPE)
    fun aPageInLandscape() = page("look-page-landscape", seen(page), status = 0)

    @Test
    fun refused() = page("look-refused", LookState(refused = FakeLookLink.NOT_ALLOWED, loading = false), "Studio Display", isPage = false)

    @Test
    fun paused() = page("look-paused", seen(page).copy(paused = true, live = false))

    @Test
    fun offline() = page("look-offline", seen(screen).copy(lost = true), "Built-in display", isPage = false, online = false)

    @Test
    fun first() = page("look-first", LookState())

    @Test
    fun targets() = show("look-targets") { LookListPage(Loaded.Ready(offers), workspace, it, {}, {}, {}) }

    @Test
    fun picker() {
        compose.show(theme == "dark") {
            MainFrame(null, 0, {}) { bottom ->
                LookPage(LookView("Checkout", true, seenOnce, NOW, true), bottom, LookActions(back = {}))
                TargetSheet(Loaded.Ready(offers), workspace, page, {}, {})
            }
        }
        compose.mainClock.advanceTimeBy(1_000)
        capture("look-picker-$theme")
    }

    private val seenOnce by lazy { seen(page) }

    private val pictures = PictureStore(Dispatchers.Unconfined) { note, _, side -> look.notePicture(note.toLong(), side) }

    private fun keepPictures() = runBlocking { look.notes.value.mapNotNull(noteShot).forEach { pictures.load(it, 512) } }
    private val noteShot: (PhoneNote) -> Shot? = { it.shot }

    @Test
    fun notes() {
        keepPictures()
        val sent = look.notes.value
        show("notes") { NotesPage(sent, workspace, pictures, true, NOW / 1000, it, NotesActions({}, { _, _, _ -> }, {})) }
    }

    @Test
    fun noNotes() = show("notes-none") { NotesPage(emptyList(), workspace, pictures, true, NOW / 1000, it, NotesActions({}, { _, _, _ -> }, {})) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}
