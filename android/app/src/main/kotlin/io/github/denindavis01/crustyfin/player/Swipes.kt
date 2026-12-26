package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.content.pm.ActivityInfo.SCREEN_ORIENTATION_LOCKED
import android.media.AudioManager
import android.provider.Settings
import android.view.Window
import android.view.WindowManager.LayoutParams
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitDragOrCancellation
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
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
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.PlayerSettings
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import io.github.denindavis01.crustyfin.ui.Glyph
import io.github.denindavis01.crustyfin.ui.Label
import io.github.denindavis01.crustyfin.ui.fonts
import kotlin.math.abs
import kotlin.math.exp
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
 * video. This is a slow swipe. [SeekWay] adds to it for a fast one.
 */
internal fun swipeSeek(part: Float, length: Long): Float {
    val most = length.toFloat().coerceIn(180_000f, 10_800_000f)
    return part.sign * (30_000f * abs(part) + most * abs(part).pow(2.5f))
}

/** Up to this many dp per second a swipe is slow. */
private const val SLOW = 400f

/** From this many dp per second on, faster makes no difference. */
private const val FAST = 2_000f

/** How many times the way of a slow swipe the fastest one adds to it. */
private const val FAST_ADDS = 5f

/** For about this many milliseconds a finger's speed counts, as it jumps from one report to the next. */
private const val SPEED_LASTS = 40f

/**
 * How far one sideways swipe seeks that began at [from] in a video of [length]. Going away from where it began, a fast
 * finger adds to the way of a slow one. What it added goes away evenly on the way back. So a slow finger always finds
 * the same place again, and where it began nothing has changed, however fast it went.
 */
internal class SeekWay(private val from: Long, private val length: Long) {
    private var speed = 0f
    private var last = 0f

    /** What fast bits of the way added, in milliseconds for the whole width of the screen. */
    private var added = 0f

    /** The finger is now this [part] of the screen's width from where it began. It [moved] so many dp in so many [millis]. */
    fun to(part: Float, moved: Float, millis: Long): Float {
        val time = millis.coerceAtLeast(1).toFloat()
        speed += (moved / time * 1_000 - speed) * (1 - exp(-time / SPEED_LASTS))
        // Back at the start, and to the other side of it, it is a new swipe.
        if (part * last <= 0) {
            last = 0f
            added = 0f
        }
        val slow = swipeSeek(part, length)
        val onward = abs(slow) - abs(swipeSeek(last, length))
        last = part
        if (part == 0f) return 0f
        val times = FAST_ADDS * ((speed * part.sign - SLOW) / (FAST - SLOW)).coerceIn(0f, 1f)
        // Going to and fro doesn't add up to more than one fast swipe.
        val most = times * abs(slow) / abs(part)
        if (onward > 0 && added < most) added = (added + times * onward / abs(part)).coerceAtMost(most)
        // Not past the end of the video, or the way back would begin with nothing happening.
        val room = (if (part > 0) length - from else from) - abs(slow)
        added = added.coerceIn(0f, (room / abs(part)).coerceAtLeast(0f))
        return slow + added * part
    }
}

/** What a finger does that swipes over the video: seeks, or changes the brightness or the volume. */
@Stable
class Swipes(private val model: PlayerModel, private val context: Context, private val window: Window?, private val chosen: MutableState<Float?>) {
    enum class Kind { SEEK, BRIGHTNESS, VOLUME }

    private val sound = context.getSystemService(AudioManager::class.java)
    internal val hasChapters get() = model.chapters.size > 1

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

    /** What a swipe that is called off goes back to. */
    private var before = 0f
    private var chosenBefore: Float? = null
    private var seeking = SeekWay(0, 0)

    fun begin(kind: Kind) {
        when (kind) {
            Kind.SEEK -> {
                from = model.aim ?: model.position
                // Taps just before count, also when this swipe is called off.
                model.land()
                seeking = SeekWay(from, model.duration)
                way = 0
            }
            Kind.BRIGHTNESS -> level = chosen.value ?: systemBrightness()
            Kind.VOLUME -> level = sound.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / most()
        }
        before = level
        chosenBefore = chosen.value
        this.kind = kind
        active = true
    }

    /** The finger is this [part] of the screen's width from where it began. It [moved] so many dp in so many [millis]. */
    fun seek(part: Float, moved: Float, millis: Long) {
        model.aimAt(from + seeking.to(part, moved, millis).toLong())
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
        when (kind) {
            // Back where it began, it is as if nothing happened.
            Kind.SEEK -> if (finished && abs(way) >= 1_000) model.land() else model.forgetAim()
            Kind.BRIGHTNESS -> model.keepBrightness(level)
            Kind.VOLUME -> {}
        }
        active = false
    }

    /** A second finger joined the first, so it wasn't a swipe. */
    fun callOff() {
        when (kind) {
            Kind.SEEK -> model.forgetAim()
            Kind.VOLUME -> change(before - level)
            Kind.BRIGHTNESS -> {
                chosen.value = chosenBefore
                if (chosenBefore == null) light(LayoutParams.BRIGHTNESS_OVERRIDE_NONE) else apply()
            }
        }
        active = false
    }

    /** Takes the brightness of last time, if it is to be remembered. */
    fun recall() {
        // Without the swipe nothing could change it back.
        if (chosen.value == null && model.settings.swipeLevels) chosen.value = model.settings.brightness
        apply()
    }

    /** The brightness is this window's only. The device goes back to its own when the player closes. */
    fun apply() {
        val level = chosen.value ?: return
        // Squared, as the eye tells dark steps apart better than bright ones.
        light((level * level).coerceAtLeast(DARKEST))
    }

    private fun light(brightness: Float) {
        window?.run { attributes = attributes.apply { screenBrightness = brightness } }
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
    LaunchedEffect(swipes, model.settings) { swipes.recall() }
    return swipes
}

/** What became of a touch: the finger left its place, a second one came, it stays where it is, or it is gone. */
private sealed interface Touch {
    class Leaves(val change: PointerInputChange) : Touch
    object Joined : Touch
    object Stays : Touch
    object Gone : Touch
}

/** A finger that stays this long in its place is held there. Longer than usual, as a slow swipe begins slowly. */
private const val HELD = 650L

/** What a finger moves that is held in its place. */
private val Trembling = 3.dp

/** So far from where a held finger led, the other side is a jump of its own. */
private const val REGRETS = 10_000L

/** A second finger that comes later than this doesn't belong to a pinch. */
private const val JOINS = 300L

private fun PointerEvent.fingers() = changes.count { it.pressed }

/** [pinches]: a second finger counts. [holds]: and so does staying in one place. */
private suspend fun AwaitPointerEventScope.follow(down: PointerInputChange, moves: Boolean, pinches: Boolean, holds: Boolean): Touch {
    var furthest = 0f
    suspend fun AwaitPointerEventScope.next(): Touch {
        while (true) {
            val event = awaitPointerEvent()
            if (pinches && event.fingers() > 1) return Touch.Joined
            val finger = event.changes.find { it.id == down.id }
            if (finger == null || !finger.pressed || finger.isConsumed) return Touch.Gone
            furthest = maxOf(furthest, (finger.position - down.position).getDistance())
            if (moves && furthest >= viewConfiguration.touchSlop) return Touch.Leaves(finger)
        }
    }
    if (holds) {
        withTimeoutOrNull(HELD) { next() }?.let { return it }
        if (furthest < Trembling.toPx()) return Touch.Stays
    }
    return next()
}

/** So that nothing else takes what is left of this touch for a tap or a swipe. */
private suspend fun AwaitPointerEventScope.useUp() {
    while (currentEvent.fingers() > 0) awaitPointerEvent().changes.forEach { it.consume() }
}

/** [onHold] is told on which side of the video a finger is held. */
fun Modifier.swipes(swipes: Swipes, zoom: Zoom, wanted: PlayerSettings, onHold: (Int) -> Unit) = pointerInput(swipes, zoom, wanted) {
    suspend fun AwaitPointerEventScope.pinch() {
        zoom.begin()
        try {
            while (true) {
                val event = awaitPointerEvent()
                if (event.fingers() > 1) zoom.by(event.calculateZoom())
                event.changes.forEach { it.consume() }
                if (event.fingers() < 2) break
            }
        } finally {
            zoom.end()
        }
        useUp()
    }
    awaitEachGesture {
        val down = awaitFirstDown()
        val (x, y) = down.position
        val still = viewConfiguration.touchSlop
        val edge = Edge.toPx()
        val atEdge = x < edge || y < edge || x > size.width - edge || y > size.height - edge
        val side = sideOf(x, size.width)
        val holds = wanted.holdChapters && !atEdge && side != 0 && swipes.hasChapters
        val start = when (val touch = follow(down, moves = !atEdge, wanted.pinchZoom, holds)) {
            is Touch.Leaves -> touch.change
            Touch.Joined -> return@awaitEachGesture pinch()
            Touch.Stays -> {
                onHold(side)
                return@awaitEachGesture useUp()
            }
            Touch.Gone -> return@awaitEachGesture
        }
        start.consume()
        val gone = start.position - down.position
        // The first bit of the way only tells a swipe from a tap. It counts for nothing in both directions.
        fun counted(way: Float) = way.sign * (abs(way) - still).coerceAtLeast(0f)
        val kind = when {
            abs(gone.x) > abs(gone.y) -> Swipes.Kind.SEEK
            x < size.width / 2f -> Swipes.Kind.BRIGHTNESS
            else -> Swipes.Kind.VOLUME
        }
        if (if (kind == Swipes.Kind.SEEK) !wanted.swipeSeek else !wanted.swipeLevels) {
            // Two fingers that don't come down together still pinch.
            while (currentEvent.fingers() == 1) awaitPointerEvent().changes.forEach { it.consume() }
            if (currentEvent.fingers() > 1) if (wanted.pinchZoom) pinch() else useUp()
            return@awaitEachGesture
        }
        swipes.begin(kind)
        var finished = false
        var joined = false
        fun seek(to: Float, moved: Float, millis: Long) = swipes.seek(counted(to - x) / size.width, moved.toDp().value, millis)
        fun change(by: Float) = swipes.change(-by / (size.height * WHOLE_SWIPE))
        try {
            if (kind == Swipes.Kind.SEEK) seek(start.position.x, gone.x, start.uptimeMillis - down.uptimeMillis) else change(counted(gone.y))
            var finger = start.id
            while (true) {
                val now = awaitDragOrCancellation(finger) ?: break
                if (now.changedToUpIgnoreConsumed()) {
                    finished = true
                    break
                }
                if (wanted.pinchZoom && currentEvent.fingers() > 1 && now.uptimeMillis - down.uptimeMillis < JOINS) {
                    joined = true
                    break
                }
                val moved = now.positionChange()
                if (kind == Swipes.Kind.SEEK) seek(now.position.x, moved.x, now.uptimeMillis - now.previousUptimeMillis) else change(moved.y)
                now.consume()
                finger = now.id
            }
        } finally {
            if (joined) swipes.callOff() else swipes.end(finished)
        }
        if (joined) pinch()
    }
}

/** The third of the video a finger is on: -1 for the left, 1 for the right. */
internal fun sideOf(x: Float, width: Int) = when {
    x < width / 3f -> -1
    x > width * 2 / 3f -> 1
    else -> 0
}

/** Within this much of a size that fits, it is that size. */
private const val STICKS = 0.06f

/** How large the picture is: all of it on screen, without black bars, or anything a pinch makes it. */
@Stable
class Zoom(private val model: PlayerModel, private val chosen: MutableState<Float?>) {
    var room by mutableStateOf(IntSize.Zero)
    var active by mutableStateOf(false)
        private set

    /** What the fingers ask for, before it sticks to a size that fits. */
    private var asked = 1f

    /** So many times as large the picture leaves no black bars. */
    private val fill: Float
        get() {
            if (room.width == 0 || room.height == 0) return 1f
            val wider = model.shape * room.height / room.width
            return maxOf(wider, 1 / wider)
        }
    private val now get() = chosen.value ?: if (model.settings.startFilled) FILLS else 1f
    val fills get() = now == FILLS

    /** How many times as large as when all of it is on screen. */
    val times get() = if (fills) fill else now.coerceAtMost(most())

    private fun most() = maxOf(2f, fill * 1.25f)

    fun begin() {
        asked = times
        active = true
    }

    fun by(factor: Float) {
        asked = (asked * factor).coerceIn(1f, most())
        chosen.value = when {
            asked < 1 + STICKS -> 1f
            abs(asked / fill - 1) < STICKS -> FILLS
            else -> asked
        }
    }

    fun end() {
        active = false
    }

    fun fill(on: Boolean) {
        chosen.value = if (on) FILLS else 1f
    }

    private companion object {
        /** Stands for whatever fills the screen, which differs from video to video and when the phone is turned. */
        const val FILLS = 0f
    }
}

@Composable
fun rememberZoom(model: PlayerModel): Zoom {
    val chosen = rememberSaveable { mutableStateOf<Float?>(null) }
    return remember(model) { Zoom(model, chosen) }
}

/** Something a gesture does or did, at the top of the video. It stays a moment after [active]. */
@Composable
private fun BoxScope.Says(active: Boolean, modifier: Modifier, content: @Composable RowScope.() -> Unit) {
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(active) {
        if (!active) delay(500)
        visible = active
    }
    AnimatedVisibility(visible, modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
        Row(
            Modifier.background(OnVideo, CircleShape).height(32.dp).padding(horizontal = 14.dp),
            Arrangement.spacedBy(10.dp), Alignment.CenterVertically, content,
        )
    }
}

/** Says how large a pinch makes the picture. */
@Composable
fun BoxScope.ZoomSays(zoom: Zoom, modifier: Modifier) = Says(zoom.active, modifier) {
    val times = zoom.times
    Label(if (zoom.fills) tr("Fill") else if (times == 1f) tr("Fit") else "${(times * 100).roundToInt()}%", style = fonts.label)
}

/** Holds one side of the video to go to the chapter that way. The other side soon after goes back to where that began. */
@Stable
class ChapterHolds(private val model: PlayerModel) {
    var side by mutableIntStateOf(0)
        private set
    var name by mutableStateOf("")
        private set
    var times by mutableIntStateOf(0)
        private set
    var active by mutableStateOf(false)
        private set

    private class Went(val side: Int, val from: Long, val to: Long)

    private val went = ArrayDeque<Went>()
    private var title = model.playing

    /** Returns whether it went anywhere. */
    fun go(side: Int): Boolean {
        val at = model.position
        if (title != model.playing || went.isNotEmpty() && abs(at - went.last().to) > REGRETS) went.clear()
        title = model.playing
        if (went.isNotEmpty() && went.last().side == -side) {
            val from = went.removeAt(went.lastIndex).from
            model.goTo(from / 1000.0)
            name = trf("Back to {}", clock(from))
        } else {
            val chapter = model.toChapter(side) ?: return false
            went += Went(side, at, (chapter.startSecs * 1000).toLong())
            name = chapter.name
        }
        this.side = side
        active = true
        times++
        return true
    }

    suspend fun fade() {
        delay(1_500)
        active = false
    }
}

@Composable
fun BoxScope.ChapterHoldsSay(holds: ChapterHolds, modifier: Modifier) {
    LaunchedEffect(holds.times) { if (holds.active) holds.fade() }
    Says(holds.active, modifier.padding(horizontal = 24.dp)) {
        if (holds.side < 0) Glyph(R.drawable.ic_skip_back, Color.White, 16.dp)
        Label(holds.name, Modifier.weight(1f, fill = false), fonts.label)
        if (holds.side > 0) Glyph(R.drawable.ic_skip_forward, Color.White, 16.dp)
    }
}

/** Shows the brightness or the volume while a swipe changes it. */
@Composable
fun BoxScope.SwipeSays(swipes: Swipes, modifier: Modifier) = Says(swipes.active && swipes.kind != Swipes.Kind.SEEK, modifier) {
    val level = swipes.level
    val (icon, name) = when {
        swipes.kind == Swipes.Kind.BRIGHTNESS -> R.drawable.ic_sun to tr("Brightness")
        else -> (if (level == 0f) R.drawable.ic_volume_x else R.drawable.ic_volume) to tr("Volume")
    }
    Glyph(icon, Color.White, 16.dp)
    val says = Modifier.semantics {
        contentDescription = name
        stateDescription = "${(level * 100).roundToInt()}%"
    }
    Box(says.width(120.dp).height(3.dp).clip(CircleShape).background(Color(0x4DFFFFFF))) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(level).background(Color.White))
    }
}

/** Taps twice on one side of the video to go one step that way, and each further tap goes on. */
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
        val went = model.aimBy(model.stepTo(side))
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
