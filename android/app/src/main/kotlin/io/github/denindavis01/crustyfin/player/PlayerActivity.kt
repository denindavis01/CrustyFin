package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.content.Intent
import android.graphics.Color.TRANSPARENT
import android.os.Build
import android.os.Bundle
import android.view.WindowManager.LayoutParams
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.LaunchedEffect
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.ViewModel
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.CrustyApp
import io.github.denindavis01.crustyfin.ui.Look
import io.github.denindavis01.crustyfin.ui.Palette
import io.github.denindavis01.crustyfin.ui.StartColors
import kotlinx.coroutines.ExperimentalCoroutinesApi

/** Keeps the player when the activity is made again, and ends it when the activity is done. */
class PlayerKeeper : ViewModel() {
    var model: PlayerModel? = null
    override fun onCleared() {
        model?.close()
    }
}

/** Plays one title over the whole screen. */
class PlayerActivity : ComponentActivity() {
    private val keeper: PlayerKeeper by viewModels()

    @OptIn(ExperimentalCoroutinesApi::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        val bars = SystemBarStyle.dark(TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        super.onCreate(savedInstanceState)
        val graph = (application as CrustyApp).graph
        val order = graph.order
        graph.order = null
        if (keeper.model == null && order == null) {
            // The system closed the app and brings it back. The page this was started from is below.
            finish()
            return
        }
        // The page this was started from is only there once the core is.
        val core = AppCore(graph.core.getCompleted(), graph.events, graph.scope)
        val model = keeper.model
            ?: PlayerModel(core, ExoEngine(applicationContext, graph.http), order!!, applicationContext::deviceCaps)
        keeper.model = model
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = if (Build.VERSION.SDK_INT >= 30) {
                    LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                } else {
                    LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                }
            }
        }
        setContent {
            // White on black whatever the theme: it's drawn over video.
            Look(Palette(StartColors), graph.isTv) { PlayerScreen(model, core) }
            LaunchedEffect(model.closed) { if (model.closed) finish() }
        }
    }

    override fun onStart() {
        super.onStart()
        keeper.model?.onForeground()
    }

    override fun onStop() {
        // When a system setting changes, the activity is made again and the video plays on.
        if (!isChangingConfigurations) keeper.model?.onBackground()
        super.onStop()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) return
        WindowCompat.getInsetsController(window, window.decorView).run {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    companion object {
        fun start(from: Context, order: PlayOrder) {
            // Kept in memory only, so nothing plays when the system brings a closed app back.
            (from.applicationContext as CrustyApp).graph.order = order
            from.startActivity(Intent(from, PlayerActivity::class.java))
        }
    }
}
