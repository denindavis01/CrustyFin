package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.content.pm.ActivityInfo.SCREEN_ORIENTATION_LOCKED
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
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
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
import kotlin.math.sign
import kotlin.math.sqrt
import kotlinx.coroutines.delay

/** This close to the edge a swipe is for the system: its bars, or going back. */
private val Edge = 32.dp

/** How much of the height it takes from the darkest to the brightest, or from silence to the loudest. */
private const val WHOLE_SWIPE = 0.8f

/** Below this a window can be black on some screens. */
private const val DARKEST = 0.004f

/**
 * How many milliseconds a sideways swipe seeks that went over this [part] of the screen, in a video of [length]. The
 * further it goes, the more each bit of the way counts: first seconds, then minutes, and the whole screen is the whole
 * video. It only depends on where the finger is, so going back to where it began takes everything back.
 */
internal fun swipeSeek(part: Float, length: Long): Float {
    val most = length.toFloat().coerceIn(180_000f, 10_800_000f)
    return part.sign * (30_000f * abs(part) + most * abs(part).pow(2.5f))
}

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

    fun begin(kind: Kind) {
        when (kind) {
            Kind.SEEK -> {
                from = model.aim ?: model.position
                // Taps just before count, also when this swipe is called off.
                model.land()
                way = 0
            }
            Kind.BRIGHTNESS -> level = chosen.value ?: systemBrightness()
            Kind.VOLUME -> level = sound.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / most()
        }
        this.kind = kind
        active = true
    }

    /** The finger is this [part] of the screen's width from where it began. */
    fun seek(part: Float) {
        model.aimAt(from + swipeSeek(part, model.duration).toLong())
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
        // Back where it began, it is as if nothing happened.
        if (kind == Kind.SEEK) if (finished && abs(way) >= 1_000) model.land() else model.forgetAim()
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

/** [locked]: the screen also stays the way round it is now held. */
@Composable
fun rememberSwipes(model: PlayerModel, locked: Boolean): Swipes {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val window = activity?.window
    LaunchedEffect(activity, locked) {
        if (activity == null) return@LaunchedEffect
        if (locked) {
            activity.requestedOrientation = SCREEN_ORIENTATION_LOCKED
        } else if (activity.requestedOrientation == SCREEN_ORIENTATION_LOCKED) {
            activity.requestedOrientation = activity.packageManager.getActivityInfo(activity.componentName, 0).screenOrientation
        }
    }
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
        val still = viewConfiguration.touchSlop
        val edge = Edge.toPx()
        if (x < edge || y < edge || x > size.width - edge || y > size.height - edge) return@awaitEachGesture
        val start = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
        val gone = start.position - down.position
        // The first bit of the way only tells a swipe from a tap. It counts for nothing in both directions.
        fun counted(way: Float) = way.sign * (abs(way) - still).coerceAtLeast(0f)
        swipes.begin(
            when {
                abs(gone.x) > abs(gone.y) -> Swipes.Kind.SEEK
                x < size.width / 2f -> Swipes.Kind.BRIGHTNESS
                else -> Swipes.Kind.VOLUME
            },
        )
        var finished = false
        fun seek(to: Float) = swipes.seek(counted(to - x) / size.width)
        fun change(by: Float) = swipes.change(-by / (size.height * WHOLE_SWIPE))
        try {
            if (swipes.kind == Swipes.Kind.SEEK) seek(start.position.x) else change(counted(gone.y))
            finished = drag(start.id) { now ->
                if (swipes.kind == Swipes.Kind.SEEK) seek(now.position.x) else change(now.positionChange().y)
                now.consume()
            }
        } finally {
            swipes.end(finished)
        }
    }
}

/** Shows the brightness or the volume while a swipe changes it. */
@Composable
fun BoxScope.SwipeSays(swipes: Swipes, modifier: Modifier) {
    var visible by remember { mutableStateOf(false) }
    val changing = swipes.active && swipes.kind != Swipes.Kind.SEEK
    LaunchedEffect(changing) {
        if (!changing) delay(500)
        visible = changing
    }
    AnimatedVisibility(visible, modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
        val level = swipes.level
        val (icon, name) = when {
            swipes.kind == Swipes.Kind.BRIGHTNESS -> R.drawable.ic_sun to tr("Brightness")
            else -> (if (level == 0f) R.drawable.ic_volume_x else R.drawable.ic_volume) to tr("Volume")
        }
        Row(
            Modifier.background(OnVideo, CircleShape).height(32.dp).padding(horizontal = 14.dp).semantics(mergeDescendants = true) {
                contentDescription = name
                stateDescription = "${(level * 100).roundToInt()}%"
            },
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            Glyph(icon, Color.White, 16.dp)
            Box(Modifier.width(120.dp).height(3.dp).clip(CircleShape).background(Color(0x4DFFFFFF))) {
                Box(Modifier.fillMaxHeight().fillMaxWidth(level).background(Color.White))
            }
        }
    }
}

/** Taps twice on one side of the video to go ten seconds that way, and each further tap goes on. */
@Stable
class Jumps(private val model: PlayerModel) {
    /** -1 for back, 1 for ahead. It stays while the text fades. */
    var side by mutableIntStateOf(0)
        private set

    /** How far they went together. */
    var way by mutableLongStateOf(0L)
        private set

    /** Counts the taps, so each can keep the text a little longer. */
    var taps by mutableIntStateOf(0)
        private set
    var active by mutableStateOf(false)
        private set

    /** Whether one more tap on this side belongs to those before it. */
    fun goOn(side: Int) = active && side == this.side

    fun tap(side: Int) {
        val before = if (goOn(side)) way else 0L
        val went = model.aimBy(side * STEP)
        if (model.aim == null) return
        this.side = side
        way = before + went
        active = true
        taps++
    }

    suspend fun fade() {
        delay(JUMPS_STAY)
        active = false
    }
}

private const val JUMPS_STAY = 700L

/** Says on the tapped side how far the taps went. */
@Composable
fun BoxScope.JumpsSay(jumps: Jumps) {
    LaunchedEffect(jumps.taps) { if (jumps.active) jumps.fade() }
    val place = if (jumps.side < 0) Alignment.CenterStart else Alignment.CenterEnd
    AnimatedVisibility(jumps.active, Modifier.align(place).padding(horizontal = 72.dp), fadeIn(), fadeOut()) {
        Column(
            Modifier.size(84.dp).background(OnVideo, CircleShape), Arrangement.spacedBy(2.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
        ) {
            Glyph(if (jumps.side < 0) R.drawable.ic_rewind else R.drawable.ic_fast_forward, Color.White, 20.dp)
            Label(signed(jumps.way), style = fonts.label)
        }
    }
}

/** A way to go, as "+20 s" or "−1:30". */
internal fun signed(millis: Long): String {
    val way = abs(millis)
    return (if (millis < 0) "−" else "+") + if (way < 60_000) "${way / 1000} s" else clock(way)
}
