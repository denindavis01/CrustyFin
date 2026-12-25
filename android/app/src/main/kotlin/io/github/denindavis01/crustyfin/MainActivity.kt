package io.github.denindavis01.crustyfin

import android.content.Intent
import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.denindavis01.crustyfin.ui.AppRoot
import kotlinx.coroutines.ExperimentalCoroutinesApi

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Some launchers start another one instead of showing the app as it was left.
        if (!isTaskRoot && intent.action == Intent.ACTION_MAIN) {
            finish()
            return
        }
        setContent { AppRoot((application as CrustyApp).graph) }
    }

    /** While a device's page is open, the volume buttons are for that device. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun volumeKeys(code: Int): (() -> Unit)? {
        val app = (application as CrustyApp).graph.app
        val change = (if (app.isCompleted && !app.isCancelled) app.getCompleted().devices.volumeKeys else null) ?: return null
        return when (code) {
            KeyEvent.KEYCODE_VOLUME_UP -> ({ change(true) })
            KeyEvent.KEYCODE_VOLUME_DOWN -> ({ change(false) })
            else -> null
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val change = volumeKeys(keyCode) ?: return super.onKeyDown(keyCode, event)
        change()
        return true
    }

    // Otherwise the system still makes its sound for it.
    override fun onKeyUp(keyCode: Int, event: KeyEvent) = volumeKeys(keyCode) != null || super.onKeyUp(keyCode, event)
}
