package dev.nyx.android.agent.pictures

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.fake.FakePictures
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35])
class PictureRowTest {
    @get:Rule
    val compose = createComposeRule()

    private val shot = Shot("i", PictureRef("i:0", "check.jpg", PictureRef.Source.Read))
    private val opened = mutableListOf<Shot>()

    /** Answers with these, one after the other. */
    private class Scripted(vararg answers: Loaded<ImageBitmap>) : Pictures {
        private val left = ArrayDeque(answers.toList())
        var reads = 0
        override fun kept(shot: Shot): ImageBitmap? = null
        override suspend fun load(shot: Shot, side: Int): Loaded<ImageBitmap> {
            reads++
            return left.removeFirst()
        }
    }

    private fun show(pictures: Pictures) = compose.setContent { NyxTheme { PictureRow(listOf(shot), pictures, online = true, { opened += it }) } }

    @Test
    fun `one that could not be read is read again with a tap`() {
        val pictures = Scripted(Loaded.Failed("The Mac did not answer."), Loaded.Ready(FakePictures.draw(shot.ref, 512).asImageBitmap()))
        show(pictures)
        compose.onNodeWithContentDescription("check.jpg can’t be shown. Try again").performClick()
        compose.onNodeWithContentDescription("check.jpg").assertIsDisplayed().performClick()
        assertEquals(2, pictures.reads)
        assertEquals(listOf(shot), opened)
    }

    @Test
    fun `one that the Mac does not have any more says so and is not read again`() {
        val pictures = Scripted(Loaded.Failed("Couldn’t read the picture.", gone = true))
        show(pictures)
        compose.onNodeWithText("No longer on the Mac", useUnmergedTree = true).assertIsDisplayed()
        compose.onNodeWithContentDescription("check.jpg is no longer on the Mac").performClick()
        compose.waitForIdle()
        assertEquals(1, pictures.reads)
        assertEquals(listOf(shot), opened)
    }
}
