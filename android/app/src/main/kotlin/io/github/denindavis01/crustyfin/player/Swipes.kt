package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.media.AudioManager
import android.provider.Settings
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.ui.Glyph
import io.github.denindavis01.crustyfin.ui.Label
import io.github.denindavis01.crustyfin.ui.fonts
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlinx.coroutines.delay

/** This close to the edge a swipe is for the system: its bars, or going back. */
private val Edge = 32.dp

/** How much of the height it takes from the darkest to the brightest, or from silence to the loudest. */
private const val WHOLE_SWIPE = 0.8f

/** Below this a window can be black on some screens. */
private const val DARKEST = 0.004f

/**
 * How many milliseconds a sideways swipe over [dp] seeks, at [speed] in dp per second. Slowly it is precise, about
 * a minute and a half over the whole screen. The faster it goes, the more each bit of the way counts.
 */
internal fun swipeSeek(dp: Float, speed: Float): Float = dp * 80f * (1f + (abs(speed).coerceAtMost(3_000f) / 400f).pow(1.5f))

/** What a finger does that swipes over the video: seeks, or changes the brightness or the volume. */
@Stable
class Swipes(private val model: PlayerModel, private val context: Context, private val window: Window?, private val chosen: MutableState<Float?>) {
    enum class Kind { SEEK, BRIGHTNESS, VOLUME }

    private val sound = context.getSystemService(AudioManager::class.java)

    /** Stays what it was after the finger is gone, while it fades. */
    var kind by mutableStateOf(Kind.SEEK)
        private set
    var active by mutableStateOf(false)
        private set

    /** The brightness or the volume, from 0 to 1. */
    var level by mutableFloatStateOf(0f)
        private set

    /** How far it seeks. */
    var way by mutableLongStateOf(0L)
        private set
    private var from = 0L
    private var target = 0f

    fun begin(kind: Kind) {
        when (kind) {
            Kind.SEEK -> {
                from = model.aim ?: model.position
                target = from.toFloat()
                way = 0
            }
            Kind.BRIGHTNESS -> level = chosen.value ?: systemBrightness()
            Kind.VOLUME -> level = sound.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / most()
        }
        this.kind = kind
        active = true
    }

    fun seek(millis: Float) {
        target = (target + millis).coerceIn(0f, model.duration.toFloat())
        model.aimAt(target.toLong())
        way = (model.aim ?: from) - from
    }

    /** Changes the brightness or the volume by a [part] of all there is. */
    fun change(part: Float) {
        level = (level + part).coerceIn(0f, 1f)
        if (kind == Kind.BRIGHTNESS) {
            chosen.value = level
            apply()
        } else {
            val step = (level * most()).roundToInt()
            if (step == sound.getStreamVolume(AudioManager.STREAM_MUSIC)) return
            try {
                sound.setStreamVolume(AudioManager.STREAM_MUSIC, step, 0)
            } catch (_: SecurityException) {
                // While "Do not disturb" is on, some devices don't let apps change it.
            }
        }
    }

    fun end(finished: Boolean) {
        if (kind == Kind.SEEK) if (finished) model.land() else model.forgetAim()
        active = false
    }

    /** The brightness is this window's only. The device goes back to its own when the player closes. */
    fun apply() {
        val level = chosen.value ?: return
        // Squared, as the eye tells dark steps apart better than bright ones.
        window?.run { attributes = attributes.apply { screenBrightness = (level * level).coerceAtLeast(DARKEST) } }
    }

    private fun most() = sound.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)

    private fun systemBrightness(): Float {
        val now = Settings.System.getInt(context.contentResolver, Settings.System.SCREEN_BRIGHTNESS, 128)
        // It goes to 255 by the documentation, and further on some phones.
        val most = generateSequence(255) { it * 2 + 1 }.first { it >= now }
        return sqrt(now.toFloat() / most)
    }
}

@Composable
fun rememberSwipes(model: PlayerModel): Swipes {
    val context = LocalContext.current
    val window = LocalActivity.current?.window
    val chosen = rememberSaveable { mutableStateOf<Float?>(null) }
    val swipes = remember(model, window) { Swipes(model, context, window, chosen) }
    // After a change of a system setting the window is a new one.
    LaunchedEffect(swipes) { swipes.apply() }
    return swipes
}

fun Modifier.swipes(swipes: Swipes) = pointerInput(swipes) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val (x, y) = down.position
        val edge = Edge.toPx()
        if (x < edge || y < edge || x > size.width - edge || y > size.height - edge) return@awaitEachGesture
        val start = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
        val gone = start.position - down.position
        swipes.begin(
            when {
                abs(gone.x) > abs(gone.y) -> Swipes.Kind.SEEK
                x < size.width / 2f -> Swipes.Kind.BRIGHTNESS
                else -> Swipes.Kind.VOLUME
            },
        )
        var speed = 0f
        var finished = false
        try {
            finished = drag(start.id) { change ->
                val moved = change.positionChange()
                if (swipes.kind == Swipes.Kind.SEEK) {
                    val dp = moved.x.toDp().value
                    val millis = (change.uptimeMillis - change.previousUptimeMillis).coerceAtLeast(1)
                    // A finger's speed jumps from one report to the next.
                    speed += (dp * 1_000 / millis - speed) * 0.4f
                    swipes.seek(swipeSeek(dp, speed))
                } else {
                    swipes.change(-moved.y / (size.height * WHOLE_SWIPE))
                }
                change.consume()
            }
        } finally {
            swipes.end(finished)
        }
    }
}

/** Says what the swipe is doing. */
@Composable
fun BoxScope.SwipeSays(swipes: Swipes, modifier: Modifier) {
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(swipes.active) {
        if (!swipes.active && swipes.kind != Swipes.Kind.SEEK) delay(500)
        visible = swipes.active
    }
    AnimatedVisibility(visible, modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
        Row(
            Modifier.background(Color(0xB3000000), CircleShape).height(44.dp).padding(horizontal = 18.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            val level = swipes.level
            val (icon, name) = when (swipes.kind) {
                Swipes.Kind.SEEK -> {
                    Label((if (swipes.way < 0) "−" else "+") + clock(abs(swipes.way)), style = fonts.section)
                    return@Row
                }
                Swipes.Kind.BRIGHTNESS -> R.drawable.ic_sun to tr("Brightness")
                Swipes.Kind.VOLUME -> (if (level == 0f) R.drawable.ic_volume_x else R.drawable.ic_volume) to tr("Volume")
            }
            val percent = "${(level * 100).roundToInt()}%"
            Glyph(icon, Color.White, 20.dp)
            Box(
                Modifier.width(150.dp).height(5.dp).clip(CircleShape).background(Color(0x4DFFFFFF)).semantics {
                    contentDescription = name
                    stateDescription = percent
                },
            ) { Box(Modifier.fillMaxHeight().fillMaxWidth(level).background(Color.White)) }
            Label(percent, Modifier.width(48.dp), fonts.label)
        }
    }
}
