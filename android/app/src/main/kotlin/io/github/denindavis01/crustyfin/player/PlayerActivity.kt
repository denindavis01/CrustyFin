package io.github.denindavis01.crustyfin.player

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color.TRANSPARENT
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.util.Rational
import android.view.WindowManager.LayoutParams
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.annotation.RequiresApi
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModel
import io.github.denindavis01.crustyfin.CrustyApp
import io.github.denindavis01.crustyfin.ui.Look
import io.github.denindavis01.crustyfin.ui.Palette
import io.github.denindavis01.crustyfin.ui.StartColors
import kotlin.math.roundToInt
import kotlinx.coroutines.ExperimentalCoroutinesApi

/** The system refuses a small window whose shape, in thousandths, is outside this. */
private val Shapes = 419..2390

/** Keeps the player when the activity is made again, and ends it when the activity is done. */
class PlayerKeeper : ViewModel() {
    var model by mutableStateOf<PlayerModel?>(null)

    /** Only on a TV. It stays for all titles that remotes send, so what was muted stays so. */
    var loudness: DeviceLoudness? = null

    override fun onCleared() {
        model?.close()
    }
}

/** Plays one title over the whole screen. */
class PlayerActivity : ComponentActivity() {
    private val keeper: PlayerKeeper by viewModels()
    private var canFloat = false

    /** It is a small window over other apps. */
    private var floating by mutableStateOf(false)

    @OptIn(ExperimentalCoroutinesApi::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        val bars = SystemBarStyle.dark(TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        super.onCreate(savedInstanceState)
        val graph = graph
        val order = graph.order
        graph.order = null
        if (keeper.model == null) {
            // Without an order the system closed the app and brings it back. The page this was started from is below.
            if (order == null || order.sent?.isCurrent() == false) return finish()
            play(order)
        }
        canFloat = Build.VERSION.SDK_INT >= 26 && !graph.isTv && packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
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
            val model = keeper.model ?: return@setContent
            key(model) {
                // White on black whatever the theme: it's drawn over video.
                Look(Palette(StartColors), graph.isTv) { PlayerScreen(model, graph.app.getCompleted(), floating) }
                // While a remote's next title is on its way, the player stays for that.
                LaunchedEffect(model.closed) { if (model.closed && graph.order?.sent?.isCurrent() != true) finish() }
                LaunchedEffect(model.playsNow, model.shape) {
                    if (Build.VERSION.SDK_INT >= 26 && canFloat) setPictureInPictureParams(window(model))
                }
            }
        }
    }

    private val graph get() = (application as CrustyApp).graph

    /** Plays [order] in place of anything else. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun play(order: PlayOrder) {
        val graph = graph
        graph.player?.close()
        val engine = ExoEngine(applicationContext, graph.http)
        // Only a TV can be controlled.
        if (graph.isTv && keeper.loudness == null) keeper.loudness = applicationContext.adjustableSound()?.let(::DeviceLoudness)
        keeper.loudness?.silenceVideo = engine::silence
        // The page or remote this comes from is only there once the core is.
        val model = PlayerModel(graph.app.getCompleted(), engine, order, applicationContext::deviceCaps, loudness = keeper.loudness)
        graph.player = model
        keeper.model = model
    }

    /** A remote sent another title while this one plays. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val order = graph.order
        graph.order = null
        when {
            order?.sent?.isCurrent() == true -> play(order)
            // It was called off after what played before had ended.
            keeper.model?.closed == true -> finish()
        }
    }

    /** What the small window should look like. Newer systems open it by themselves when one leaves while a video plays. */
    @RequiresApi(26)
    private fun window(model: PlayerModel): PictureInPictureParams {
        val (width, height) = window.decorView.run { width to height }
        // The picture inside the black bars, so that it shrinks from where it is.
        val picture = Rect(0, 0, width, height).apply {
            if (width > height * model.shape) inset(((width - height * model.shape) / 2).toInt(), 0)
            else inset(0, ((height - width / model.shape) / 2).toInt())
        }
        val params = PictureInPictureParams.Builder()
            .setAspectRatio(Rational((model.shape * 1000).roundToInt().coerceIn(Shapes), 1000))
            .setSourceRectHint(picture)
        if (Build.VERSION.SDK_INT >= 31) params.setAutoEnterEnabled(model.playsNow)
        return params.build()
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        val model = keeper.model ?: return
        if (Build.VERSION.SDK_INT in 26..30 && canFloat && model.playsNow) {
            try {
                enterPictureInPictureMode(window(model))
            } catch (e: IllegalStateException) {
                // Android can refuse at such a moment. The video pauses then.
                Log.w("CrustyFin", "No small window", e)
            }
        }
    }

    @RequiresApi(26)
    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        floating = isInPictureInPictureMode
        // It was closed there, not made large again.
        if (!floating && lifecycle.currentState == Lifecycle.State.CREATED) keeper.model?.close()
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

    override fun onDestroy() {
        super.onDestroy()
        val graph = graph
        if (isFinishing && graph.player === keeper.model) graph.player = null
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
            val player = Intent(from, PlayerActivity::class.java)
            // Without a screen of the app to start from, this puts it on top of the one that is open.
            if (from !is Activity) player.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            from.startActivity(player)
        }
    }
}
