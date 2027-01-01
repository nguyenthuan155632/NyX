package dev.nyx.android.projects

import android.os.Bundle
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import dev.nyx.android.NyxApplication
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config

/** What is left of the folders with projects after the system ended the app: another activity, with nothing but what was saved. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class ProjectsSavedTest {
    private val container get() = (RuntimeEnvironment.getApplication() as NyxApplication).container

    private fun begin(saved: Bundle?): Pair<ActivityController<ComponentActivity>, ProjectsModel> {
        var model: ProjectsModel? = null
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).create(saved)
        activity.get().setContent { model = projectsModel(container, sampling = true) }
        activity.start().postCreate(saved).resume().visible()
        shadowOf(Looper.getMainLooper()).idle()
        return activity to model!!
    }

    @Test
    fun `a path that was being typed is there again`() {
        val (activity, before) = begin(null)
        before.type("~/works")
        val saved = Bundle()
        activity.pause().stop().saveInstanceState(saved).destroy()
        val (_, after) = begin(saved)
        assertNotSame(before, after)
        assertEquals("~/works", after.path)
    }
}
