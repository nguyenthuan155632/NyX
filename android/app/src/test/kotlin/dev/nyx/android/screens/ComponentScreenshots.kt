package dev.nyx.android.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.design.gallery.BannerGallery
import dev.nyx.android.design.gallery.ButtonGallery
import dev.nyx.android.design.gallery.CardGallery
import dev.nyx.android.design.gallery.DecisionGallery
import dev.nyx.android.design.gallery.DiffGallery
import dev.nyx.android.design.gallery.InputGallery
import dev.nyx.android.design.gallery.KeyGallery
import dev.nyx.android.design.gallery.ListGallery
import dev.nyx.android.design.gallery.MarkGallery
import dev.nyx.android.design.gallery.MoreStatusGallery
import dev.nyx.android.design.gallery.PaneGallery
import dev.nyx.android.design.gallery.ReplyGallery
import dev.nyx.android.design.gallery.SheetGallery
import dev.nyx.android.design.gallery.StateGallery
import dev.nyx.android.design.gallery.StatusGallery
import dev.nyx.android.design.gallery.SwitchGallery
import dev.nyx.android.design.gallery.TagGallery
import dev.nyx.android.design.gallery.TerminalGallery
import dev.nyx.android.design.gallery.ThreadGallery
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** The groups of the components board, each as wide as a column of it. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ComponentScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(name: String, content: @Composable () -> Unit) {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            NyxTheme(Palettes.getValue(theme)) { Box(Modifier.width(392.dp).background(Nyx.colors.background)) { content() } }
        }
        compose.mainClock.advanceTimeByFrame()
        compose.onRoot().captureRoboImage("$FOLDER/component-$name-$theme.png")
    }

    @Test
    fun status() = picture("status") { StatusGallery() }

    @Test
    fun moreStatus() = picture("status-more") { MoreStatusGallery() }

    @Test
    fun buttons() = picture("buttons") { ButtonGallery() }

    @Test
    fun keys() = picture("keys") { KeyGallery() }

    @Test
    fun panes() = picture("panes") { PaneGallery() }

    @Test
    fun cards() = picture("cards") { CardGallery() }

    @Test
    fun reply() = picture("reply") { ReplyGallery() }

    @Test
    fun inputs() = picture("inputs") { InputGallery() }

    @Test
    fun banners() = picture("banners") { BannerGallery() }

    @Test
    fun diff() = picture("diff") { DiffGallery() }

    @Test
    fun tags() = picture("tags") { TagGallery() }

    @Test
    fun sheet() = picture("sheet") { SheetGallery() }

    @Test
    fun mark() = picture("mark") { MarkGallery() }

    @Test
    fun switches() = picture("switches") { SwitchGallery() }

    @Test
    fun lists() = picture("lists") { ListGallery() }

    @Test
    fun states() = picture("states") { StateGallery() }

    @Test
    fun threads() = picture("threads") { ThreadGallery() }

    @Test
    fun decision() = picture("decision") { DecisionGallery() }

    @Test
    fun terminal() = picture("terminal-colours") { TerminalGallery(Palettes.getValue(theme).terminal) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = Palettes.keys.toList()
    }
}
