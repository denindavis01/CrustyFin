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
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val app = (application as CrustyApp).graph.app
        val change = if (app.isCompleted && !app.isCancelled) app.getCompleted().devices.volumeKeys else null
        val up = event.keyCode == KeyEvent.KEYCODE_VOLUME_UP
        if (change == null || !up && event.keyCode != KeyEvent.KEYCODE_VOLUME_DOWN) return super.dispatchKeyEvent(event)
        if (event.action == KeyEvent.ACTION_DOWN) change(up)
        return true
    }
}
