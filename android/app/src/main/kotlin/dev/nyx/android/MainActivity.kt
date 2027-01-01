package dev.nyx.android

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.MotionEvent
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.attach.incomingFiles
import dev.nyx.android.design.NyxTheme
import dev.nyx.android.voice.LocalVoice
import dev.nyx.android.main.FastDisplay
import dev.nyx.android.main.preferFastDisplay
import dev.nyx.android.notify.NoticeLinks
import dev.nyx.android.pair.incomingPairLink
import dev.nyx.android.settings.startIn
import dev.nyx.android.words.inEnglish

private val Configuration.isNight get() = uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

class MainActivity : ComponentActivity() {
    private val fastDisplay = FastDisplay { window.preferFastDisplay(it) }

    override fun attachBaseContext(base: Context) = super.attachBaseContext(base.inEnglish())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val container = (application as NyxApplication).container
        if (savedInstanceState == null) follow(intent)
        showBars(container.settings.settings.value.theme.palette(resources.configuration.isNight).colors.isDark)
        // The app paints all of the window itself.
        window.setBackgroundDrawable(null)
        setContent {
            val settings by container.settings.settings.collectAsStateWithLifecycle()
            val palette = settings.theme.palette(isSystemInDarkTheme())
            val dark = palette.colors.isDark
            // The icons of the system bars follow the theme of the app, which may differ from the system's.
            LaunchedEffect(dark) { showBars(dark) }
            LaunchedEffect(settings.theme) { startIn(settings.theme) }
            LaunchedEffect(settings.smoothScrolling) { fastDisplay.isOn = settings.smoothScrolling }
            NyxTheme(palette) { CompositionLocalProvider(LocalVoice provides container.voice) { NyxApp(container) } }
        }
    }

    private fun showBars(dark: Boolean) {
        val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
        enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        fastDisplay.touched()
        return super.dispatchTouchEvent(event)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        follow(intent)
    }

    /** Null also when the other app does not let this one ask. */
    private fun typeOf(uri: Uri): String? = try {
        contentResolver.getType(uri)
    } catch (_: SecurityException) {
        null
    }

    /**
     * Goes where the notification that was tapped points to, or asks about the pairing link or the files that
     * came from another app.
     */
    private fun follow(intent: Intent?) {
        val container = (application as NyxApplication).container
        NoticeLinks.openRequest(intent)?.let { container.notices.request.value = it }
        incomingPairLink(intent)?.let { container.pairLink.value = it }
        incomingFiles(intent, ::typeOf)?.let {
            if (it.isEmpty()) Toast.makeText(this, R.string.attach_share_nothing, Toast.LENGTH_LONG).show() else container.shared.value = it
        }
    }
}
