package dev.nyx.android.projects

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.SavedStateHandle
import dev.nyx.android.link.ProjectFolder
import dev.nyx.android.link.Projects
import dev.nyx.android.link.TabOrder
import dev.nyx.android.link.TabsLink
import dev.nyx.android.main.Destination
import dev.nyx.android.main.MainFrame
import dev.nyx.android.screens.PHONE
import dev.nyx.android.screens.capture
import dev.nyx.android.screens.settle
import dev.nyx.android.screens.show
import dev.nyx.android.words.phoneWords
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.ParameterizedRobolectricTestRunner.Parameters
import org.robolectric.annotation.Config

/** The page with the folders with projects. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = PHONE)
class ProjectsScreenshots(private val theme: String) {
    @get:Rule
    val compose = createComposeRule()

    private fun picture(name: String, folders: List<ProjectFolder> = SOME_PROJECTS, fontScale: Float = 1f, before: (ProjectsModel) -> Unit = {}) {
        val model = projectsModelOf(ProjectsMac(Projects(folders)))
        compose.show(theme == "dark", fontScale) { Framed { ProjectsScreen(model, online = true, it) {} } }
        compose.settle()
        before(model)
        compose.settle()
        capture("$name-$theme")
    }

    @Composable
    private fun Framed(page: @Composable (Dp) -> Unit) = MainFrame(null as Destination?, 0, {}, content = page)

    @Test
    fun workspaces() = picture("workspaces")

    @Test
    fun workspacesLargeFont() = picture("workspaces-large-font", fontScale = 2f)

    @Test
    fun none() = picture("workspaces-none", emptyList())

    @Test
    fun refused() = picture("workspaces-refused") {
        it.type("~/nowhere")
        it.add()
    }

    @Test
    fun notTakenOut() = picture("workspaces-not-taken-out") { it.remove(SOME_PROJECTS[1]) }

    companion object {
        @JvmStatic
        @Parameters(name = "{0}")
        fun themes() = listOf("light", "dark")
    }
}

internal val SOME_PROJECTS = listOf(
    ProjectFolder("a", "~/workspaces", ProjectFolder.CONFIG, 31),
    ProjectFolder("b", "~/code", ProjectFolder.PHONE, 12),
    ProjectFolder("c", "/Volumes/Work", ProjectFolder.PHONE, error = "There is no such folder on the Mac, and NyX does not make one."),
)

internal fun projectsModelOf(mac: TabsLink, say: (String) -> Unit = {}) =
    ProjectsModel({ mac }, phoneWords(), CoroutineScope(Dispatchers.Main.immediate), say, SavedStateHandle())

/** Has [all], and takes no other. */
internal class ProjectsMac(private val all: Projects) : TabsLink {
    override suspend fun projects() = Result.success(all)
    override suspend fun addProjects(path: String) =
        Result.failure<Projects>(IllegalStateException("Couldn’t add the folder: there is no such folder on the Mac, and NyX does not make one."))
    override suspend fun removeProjects(id: String) =
        Result.failure<Projects>(IllegalStateException("Couldn’t take the folder out: NyX is busy."))
    override suspend fun options() = error("not asked for")
    override suspend fun start(new: TabOrder) = error("not asked for")
    override suspend fun rename(tab: Long, name: String) = error("not asked for")
    override suspend fun close(tab: Long, force: Boolean, listed: String?) = error("not asked for")
}
