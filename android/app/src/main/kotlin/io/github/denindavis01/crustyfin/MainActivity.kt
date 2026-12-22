package io.github.denindavis01.crustyfin

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.denindavis01.crustyfin.ui.AppRoot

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
}
