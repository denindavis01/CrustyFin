package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/**
 * Remembers what had the focus on a screen, so coming back to it, even after the app was closed by
 * the system, puts the focus there again. The first time it goes to the part marked `first`.
 */
@Stable
class FocusKeeper(last: String?) {
    var last by mutableStateOf(last)

    /** Nothing on the screen has had the focus yet. */
    var waiting by mutableStateOf(true)

    /** Whether [last] still has it, rather than something else such as the TV's side menu. */
    var holds = false

    private val shown = mutableMapOf<String, FocusRequester>()

    /** Gives the focus to [id], or if that isn't on screen yet, as soon as it is. */
    fun moveTo(id: String?) {
        last = id
        waiting = true
        shown[id]?.take()
    }

    fun shows(id: String, requester: FocusRequester) {
        shown[id] = requester
    }

    fun hides(id: String, requester: FocusRequester) {
        shown.remove(id, requester)
    }
}

/**
 * When the title with the focus is taken off a list, the one now in its place gets the focus. That
 * has to happen before it leaves the screen, as the system then picks something else by itself.
 */
@Composable
fun FocusKeeper.StaysIn(ids: List<String>) {
    val before = remember { arrayOf(ids) }
    SideEffect {
        val at = before[0].indexOf(last)
        before[0] = ids
        if (holds && at >= 0 && last !in ids) moveTo(ids.getOrNull(minOf(at, ids.lastIndex)))
    }
}

/** The keeper of the screen that is shown, for what covers it for a moment. */
@Stable
class FocusPlace {
    var keeper: FocusKeeper? = null

    fun comeBack() {
        keeper?.let { it.moveTo(it.last) }
    }
}

val LocalFocusPlace = staticCompositionLocalOf { FocusPlace() }

/** [content] changes when the screen's titles do. */
@Composable
fun rememberFocusKeeper(content: Any?): FocusKeeper {
    val saver = Saver<FocusKeeper, String>(save = { it.last }, restore = { FocusKeeper(it) })
    val keeper = rememberSaveable(saver = saver) { FocusKeeper(null) }
    val place = LocalFocusPlace.current
    DisposableEffect(keeper) {
        place.keeper = keeper
        onDispose { if (place.keeper === keeper) place.keeper = null }
    }
    LaunchedEffect(keeper.waiting, content) {
        if (keeper.waiting && keeper.last != null && content != null) {
            // What had the focus is gone, as when it was taken off a row.
            delay(600)
            keeper.last = null
        }
    }
    return keeper
}

@Composable
fun Modifier.keepsFocus(keeper: FocusKeeper, id: String, first: Boolean = false): Modifier {
    val requester = remember { FocusRequester() }
    val focused = remember { booleanArrayOf(false) }
    DisposableEffect(keeper, id) {
        keeper.shows(id, requester)
        // The same place can get another title.
        if (focused[0]) keeper.last = id
        onDispose { keeper.hides(id, requester) }
    }
    if (keeper.waiting && (if (keeper.last == null) first else keeper.last == id)) {
        LaunchedEffect(id) {
            // It can only take the focus once it has been laid out. With touch nothing can.
            withFrameNanos {}
            requester.take()
        }
    }
    return focusRequester(requester).onFocusChanged {
        focused[0] = it.isFocused
        if (!it.isFocused) {
            if (keeper.last == id) keeper.holds = false
        } else if (!keeper.waiting || keeper.last == null || keeper.last == id) {
            keeper.last = id
            keeper.waiting = false
            keeper.holds = true
        }
    }
}

/** Asks for the focus, which fails harmlessly when nothing on screen can have it. */
fun FocusRequester.take() {
    try {
        requestFocus()
    } catch (_: IllegalStateException) {
        // Not laid out any more.
    }
}

/**
 * Something to press, with a finger or a remote. With the focus it grows by [grow] and gets a ring.
 * Holding it, or the remote's menu button, calls [onHold].
 */
@Composable
fun Modifier.pressable(
    shape: Shape,
    onClick: () -> Unit,
    onHold: (() -> Unit)? = null,
    enabled: Boolean = true,
    grow: Float = 1.04f,
    ring: Boolean = true,
): Modifier {
    val source = remember { MutableInteractionSource() }
    // Not from the source, which says nothing about a focus that came before anyone listened.
    var focused by remember { mutableStateOf(false) }
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.97f else if (focused) grow else 1f, label = "scale")
    return graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
        .then(if (focused && ring) Modifier.border(3.dp, colors.accent, shape) else Modifier)
        .onPreviewKeyEvent {
            val menu = onHold != null && it.key == Key.Menu
            if (menu && it.type == KeyEventType.KeyUp) onHold()
            menu
        }
        .onFocusChanged { focused = it.isFocused }
        .combinedClickable(
            interactionSource = source,
            indication = null,
            enabled = enabled,
            onLongClick = onHold,
            onClick = onClick,
        )
}

/** Going down to this group lands on [first] if it can have the focus, not on what is nearest. */
fun Modifier.downTo(first: FocusRequester) =
    focusProperties { onEnter = { if (requestedFocusDirection == FocusDirection.Down) first.take() } }.focusGroup()

private val Arrows = mapOf(
    Key.DirectionUp to FocusDirection.Up,
    Key.DirectionDown to FocusDirection.Down,
    Key.DirectionLeft to FocusDirection.Left,
    Key.DirectionRight to FocusDirection.Right,
)

/** Calls [onArrow] for the remote's arrows instead of what they would do. */
fun Modifier.onArrows(onArrow: (FocusDirection) -> Unit) = onPreviewKeyEvent {
    val direction = Arrows[it.key]
    if (direction != null && it.type == KeyEventType.KeyDown) onArrow(direction)
    direction != null
}

/**
 * Lets a remote leave a text field, which otherwise keeps the arrows for its cursor. The system only
 * does this for remotes it sees as hardware, so not for those on a phone or over HDMI.
 */
@Composable
fun Modifier.leftWithArrows(): Modifier {
    if (!sizes.isTv) return this
    val focus = LocalFocusManager.current
    return onArrows { focus.moveFocus(it) }
}

/** Scrolls so the focused card stands at the same distance from the start, as TV apps do. */
@OptIn(ExperimentalFoundationApi::class)
class Pinned(private val start: (container: Float) -> Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float =
        offset - start(containerSize)
}
