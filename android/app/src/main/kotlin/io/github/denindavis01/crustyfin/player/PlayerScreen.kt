package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.graphics.Bitmap
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import coil3.BitmapImage
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.size.Size as PictureSize
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.PlayCue
import io.github.denindavis01.crustyfin.core.SeekPicture
import io.github.denindavis01.crustyfin.fetchAhead
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import io.github.denindavis01.crustyfin.ui.CardShape
import io.github.denindavis01.crustyfin.ui.Glyph
import io.github.denindavis01.crustyfin.ui.Label
import io.github.denindavis01.crustyfin.ui.Messages
import io.github.denindavis01.crustyfin.ui.Notice
import io.github.denindavis01.crustyfin.ui.PillButton
import io.github.denindavis01.crustyfin.ui.colors
import io.github.denindavis01.crustyfin.ui.fonts
import io.github.denindavis01.crustyfin.ui.pressable
import io.github.denindavis01.crustyfin.ui.sizes
import io.github.denindavis01.crustyfin.ui.take
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

internal const val STEP = 10_000L
private const val CONTROLS_STAY = 3_000L

/** A seek mostly takes less, and then nothing needs to turn. */
private const val WAIT_SHOWS = 400L

/** Keys that the locked screen keeps to itself. Those for playing, as on a headset, still work. */
private val Steering = setOf(
    Key.Spacebar, Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight,
)

/** What has the focus when a remote is used. */
private enum class Place { ROOT, CONTROLS, CUE, PANEL, PROBLEM, LOCK }

/** What the list at the side is for. */
private enum class Side { TRACKS, CHAPTERS }

/** [floating]: it is a small window over other apps, with room for the picture only. */
@Composable
fun PlayerScreen(model: PlayerModel, core: AppCore, floating: Boolean = false) {
    val isTv = sizes.isTv
    var controls by remember { mutableStateOf(false) }
    var panel by remember { mutableStateOf(false) }
    var side by remember { mutableStateOf(Side.TRACKS) }
    fun open(which: Side) {
        side = which
        panel = true
    }
    LaunchedEffect(floating) {
        if (floating) {
            controls = false
            panel = false
        }
    }
    // The next episode has other chapters and tracks.
    LaunchedEffect(model.playing) { panel = false }
    // Each key or tap keeps the controls a little longer.
    var touched by remember { mutableIntStateOf(0) }
    val problem = model.problem
    var locked by rememberSaveable { mutableStateOf(false) }
    // Each try to use the locked screen shows how to unlock it.
    var tries by remember { mutableIntStateOf(0) }
    val shut = locked && problem == null
    // The list at the side stands alone.
    val shown = controls && !panel
    val offered = model.cue?.takeIf { !shut && !floating && !panel && (it !is PlayCue.Skip || it.fresh || controls) }

    val place = when {
        problem != null -> Place.PROBLEM
        shut -> Place.LOCK
        panel -> Place.PANEL
        controls -> Place.CONTROLS
        offered != null -> Place.CUE
        else -> Place.ROOT
    }
    val requesters = remember { Place.entries.associateWith { FocusRequester() } }
    fun at(place: Place) = requesters.getValue(place)
    LaunchedEffect(place) { at(place).take() }

    val view = LocalView.current
    SideEffect { view.keepScreenOn = !model.paused && problem == null }
    val stay = controlsStay()
    LaunchedEffect(controls, touched, model.paused, model.aim != null, panel) {
        if (controls && !model.paused && model.aim == null && !panel) {
            delay(stay)
            controls = false
        }
    }
    val back: () -> Unit = {
        when {
            shut -> tries++
            panel -> panel = false
            controls && isTv && problem == null -> controls = false
            else -> model.close()
        }
    }
    BackHandler(onBack = back)

    val keys = remember { Keys() }
    Box(
        Modifier
            .fillMaxSize()
            .background(Color.Black)
            .onPreviewKeyEvent { event ->
                touched++
                keys.handle(event) { key, held ->
                    if (shut && key in Steering) return@handle once(held) { tries++ }
                    // While the controls are hidden the arrows seek, except between two buttons.
                    val seeks = place == Place.ROOT || place == Place.CUE && offered !is PlayCue.UpNext
                    when (key) {
                        // Android 13 and later call the BackHandler themselves. Before that Compose gets the key first,
                        // and would only move the focus out of a button.
                        Key.Back -> if (Build.VERSION.SDK_INT < 33) once(held, back) else false
                        Key.MediaPlayPause, Key.Spacebar -> once(held) { model.togglePause(); controls = true }
                        Key.MediaPlay -> once(held) { if (model.paused) model.togglePause() }
                        Key.MediaPause -> once(held) { if (!model.paused) model.togglePause() }
                        Key.MediaStop -> once(held) { model.close() }
                        Key.MediaNext -> once(held) { if (model.next != null) model.playNext() }
                        Key.MediaFastForward, Key.MediaSkipForward -> model.step(1, held)
                        Key.MediaRewind, Key.MediaSkipBackward -> model.step(-1, held)
                        Key.DirectionRight -> if (seeks) model.step(1, held) else false
                        Key.DirectionLeft -> if (seeks) model.step(-1, held) else false
                        Key.DirectionUp, Key.DirectionDown ->
                            if (place == Place.ROOT || place == Place.CUE) once(held) { controls = true } else false
                        Key.DirectionCenter, Key.Enter, Key.NumPadEnter ->
                            if (place == Place.ROOT) once(held) { model.togglePause(); controls = true } else false
                        else -> false
                    }
                }
            }
            .focusRequester(at(Place.ROOT))
            .focusable(),
    ) {
        val swipes = if (isTv) null else rememberSwipes(model, locked)
        val jumps = remember(model) { Jumps(model) }
        val seeking = swipes?.takeIf { it.active && it.kind == Swipes.Kind.SEEK }
        // Double taps say themselves how far they go.
        val bar = shown || seeking != null || model.aim != null && !jumps.active
        model.Picture(Modifier.fillMaxSize(), raised = bar)
        if (floating) {
            problem?.let { Label(it.text, Modifier.align(Alignment.Center).padding(12.dp), fonts.small, lines = 3, align = TextAlign.Center) }
            return@Box
        }
        if (swipes != null && problem == null) {
            val visible by rememberUpdatedState(controls)
            Box(
                // The same for those who can't see where to tap.
                Modifier.fillMaxSize().semantics {
                    contentDescription = model.playing?.title.orEmpty()
                    onClick(tr("Show the controls")) { touched++; controls = true; true }
                    customActions = listOf(
                        CustomAccessibilityAction(tr("Back 10 seconds")) { model.aimBy(-STEP); true },
                        CustomAccessibilityAction(tr("Forward 10 seconds")) { model.aimBy(STEP); true },
                    )
                }.pointerInput(jumps) {
                    fun side(at: Offset) = when {
                        at.x < size.width / 3f -> -1
                        at.x > size.width * 2 / 3f -> 1
                        else -> 0
                    }
                    var counted = false
                    detectTapGestures(
                        onPress = {
                            counted = jumps.goOn(side(it))
                            if (counted && tryAwaitRelease()) jumps.tap(side(it))
                        },
                        onDoubleTap = {
                            if (!counted) if (side(it) == 0) model.togglePause() else jumps.tap(side(it))
                        },
                        onTap = {
                            if (!counted) {
                                touched++
                                controls = !visible
                            }
                        },
                    )
                }.swipes(swipes),
            )
        }
        if (problem != null) {
            Column(Modifier.fillMaxSize().background(Color.Black)) {
                Notice(model.playing?.title ?: tr("This didn't play"), problem.text) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        val first = Modifier.focusRequester(at(Place.PROBLEM))
                        problem.again?.let { PillButton(tr("Try again"), it, first, R.drawable.ic_refresh_cw, filled = true) }
                        PillButton(tr("Back"), model::close, if (problem.again == null) first else Modifier)
                    }
                }
            }
            return@Box
        }
        var slow by remember { mutableStateOf(false) }
        LaunchedEffect(model.waiting) {
            if (model.waiting) delay(WAIT_SHOWS)
            slow = model.waiting
        }
        if (slow) CircularProgressIndicator(Modifier.align(Alignment.Center).size(36.dp), Color.White, strokeWidth = 2.dp)

        AnimatedVisibility(shown, Modifier.fillMaxSize(), fadeIn(), fadeOut()) {
            Box(Modifier.fillMaxSize().background(Scrim)) {
                TopLine(model, onLock = { locked = true; controls = false })
                if (!isTv && !slow) {
                    val button = Modifier.align(Alignment.Center).background(Color(0x66000000), CircleShape)
                    PauseButton(model, button.focusRequester(at(Place.CONTROLS)), 56.dp)
                }
            }
        }
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().windowInsetsPadding(WindowInsets.displayCutout)
                .padding(sizes.sideMargin, if (isTv) 28.dp else 10.dp),
        ) {
            offered?.let { Box(Modifier.align(Alignment.End).padding(bottom = 8.dp)) { Offer(model, it, Modifier.focusRequester(at(Place.CUE))) } }
            AnimatedVisibility(bar, enter = fadeIn(), exit = fadeOut()) {
                Column {
                    if (!isTv && shown && model.aim == null) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Label("${clock(model.position)} / ${clock(model.duration)}", Modifier.padding(end = 6.dp), fonts.small)
                            Box(Modifier.weight(1f)) { ChapterButton(model) { open(Side.CHAPTERS) } }
                            model.next?.let { PlainButton(R.drawable.ic_skip_forward, tr("Next episode"), model::playNext) }
                            PlainButton(R.drawable.ic_subtitles, tr("Sound and subtitles"), { open(Side.TRACKS) })
                        }
                    }
                    SeekBar(model, seeking?.way)
                    if (isTv && shown) {
                        Row(Modifier.padding(top = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                            PauseButton(model, Modifier.focusRequester(at(Place.CONTROLS)))
                            model.next?.let { PlainButton(R.drawable.ic_skip_forward, tr("Next episode"), model::playNext) }
                            PlainButton(R.drawable.ic_subtitles, tr("Sound and subtitles"), { open(Side.TRACKS) })
                            ChapterButton(model) { open(Side.CHAPTERS) }
                        }
                    }
                }
            }
        }
        // A tap beside the panel closes it.
        if (panel && !isTv) Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { panel = false } })
        AnimatedVisibility(panel, Modifier.align(Alignment.CenterEnd), fadeIn(), fadeOut()) {
            val first = Modifier.focusRequester(at(Place.PANEL))
            when (side) {
                Side.TRACKS -> TrackPanel(model, panel, first) { panel = false }
                Side.CHAPTERS -> ChapterPanel(model, panel, first) { panel = false }
            }
        }
        swipes?.let { SwipeSays(it, Modifier.padding(top = 20.dp)) }
        JumpsSay(jumps)
        SheetsAhead(model)
        if (shut) Locked(tries, Modifier.focusRequester(at(Place.LOCK)), onTry = { tries++ }, onUnlock = { locked = false; controls = true })
        Messages(core)
    }
}

/** Dark only where text stands. The rest of the picture stays as it is. */
private val Scrim = Brush.verticalGradient(
    0f to Color(0x99000000), 0.25f to Color.Transparent, 0.6f to Color.Transparent, 1f to Color(0xB3000000),
)

/** Behind what is drawn straight over the video. */
internal val OnVideo = Color(0x99000000)

/** Longer for those who asked Android for more time, and for TalkBack. */
@Composable
private fun controlsStay(): Long =
    LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(CONTROLS_STAY, containsControls = true) ?: CONTROLS_STAY

private inline fun once(held: Int, act: () -> Unit): Boolean {
    if (held == 0) act()
    return true
}

/** Seeks by one step. Holding the button takes longer and longer steps. */
private fun PlayerModel.step(direction: Int, held: Int): Boolean {
    val step = when {
        held < 15 -> STEP
        held < 40 -> 3 * STEP
        else -> 6 * STEP
    }
    if (held % 3 == 0) aimBy(direction * step)
    return true
}

/** Remote buttons: a press that was used here isn't also let go of somewhere else. */
private class Keys {
    private val used = mutableSetOf<Key>()

    fun handle(event: KeyEvent, act: (Key, held: Int) -> Boolean): Boolean = when (event.type) {
        KeyEventType.KeyDown -> act(event.key, event.nativeKeyEvent.repeatCount).also { if (it) used += event.key }
        KeyEventType.KeyUp -> used.remove(event.key)
        else -> false
    }
}

/** Only its icon, so that little of the video is covered. */
@Composable
private fun PlainButton(@DrawableRes icon: Int, description: String, onClick: () -> Unit, modifier: Modifier = Modifier, size: Dp = 44.dp) = Box(
    modifier
        .semantics {
            role = Role.Button
            contentDescription = description
        }
        .pressable(CircleShape, onClick)
        .size(size),
    Alignment.Center,
) { Glyph(icon, Color.White, size * 0.45f) }

/** One button for both, so it keeps the focus. */
@Composable
private fun PauseButton(model: PlayerModel, modifier: Modifier, size: Dp = 44.dp) {
    val (icon, name) = if (model.paused) R.drawable.ic_play_filled to tr("Play") else R.drawable.ic_pause to tr("Pause")
    PlainButton(icon, name, model::togglePause, modifier, size)
}

/** The chapter the video is in, if it has any. Pressed, it opens the list of them. */
@Composable
private fun ChapterButton(model: PlayerModel, onClick: () -> Unit) {
    if (model.chapters.size < 2) return
    val name = model.chapterAt(model.position)?.name ?: tr("Chapters")
    Row(
        Modifier
            .semantics(mergeDescendants = true) {
                role = Role.Button
                contentDescription = "${tr("Chapters")}: $name"
            }
            .pressable(CircleShape, onClick, grow = 1f).height(44.dp).padding(horizontal = 10.dp),
        Arrangement.spacedBy(2.dp),
        Alignment.CenterVertically,
    ) {
        Label(name, Modifier.weight(1f, fill = false), fonts.small, colors.textSecondary)
        Glyph(R.drawable.ic_chevron_right, colors.text, 14.dp)
    }
}

@Composable
private fun BoxScope.TopLine(model: PlayerModel, onLock: () -> Unit) {
    val playing = model.playing ?: return
    val isTv = sizes.isTv
    Row(
        Modifier.align(Alignment.TopStart).fillMaxWidth().windowInsetsPadding(WindowInsets.displayCutout)
            .padding(horizontal = if (isTv) sizes.sideMargin else 6.dp, vertical = if (isTv) 28.dp else 6.dp),
        Arrangement.spacedBy(4.dp),
        Alignment.CenterVertically,
    ) {
        if (!isTv) PlainButton(R.drawable.ic_arrow_left, tr("Back"), model::close)
        Column(Modifier.weight(1f)) {
            Label(playing.title, style = if (isTv) fonts.section else fonts.label)
            if (playing.subtitle.isNotEmpty()) Label(playing.subtitle, style = fonts.small, color = colors.textSecondary)
        }
        if (!isTv) PlainButton(R.drawable.ic_lock, tr("Lock the screen"), onLock)
    }
}

/** Takes every touch, so none does anything by accident. A tap shows the way out for a moment. */
@Composable
private fun BoxScope.Locked(tries: Int, button: Modifier, onTry: () -> Unit, onUnlock: () -> Unit) {
    var shown by remember { mutableStateOf(true) }
    val stay = controlsStay()
    LaunchedEffect(tries) {
        shown = true
        delay(stay)
        shown = false
    }
    Box(
        Modifier
            .fillMaxSize()
            .semantics {
                contentDescription = tr("The screen is locked")
                onClick { onTry(); true }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown()
                    onTry()
                }
            },
    )
    // It stays there unseen, to keep the focus. Then a press only shows it.
    val alpha by animateFloatAsState(if (shown) 1f else 0f, label = "unlock")
    PillButton(
        tr("Unlock"), { if (shown) onUnlock() else onTry() },
        button.align(Alignment.BottomCenter).padding(bottom = 32.dp).alpha(alpha).background(OnVideo, CircleShape), R.drawable.ic_lock_open,
    )
}

/** Where the video is, and where a seek will go, with a picture of it. [way]: how far a swipe has gone. */
@Composable
private fun SeekBar(model: PlayerModel, way: Long?) {
    val isTv = sizes.isTv
    val at = model.aim ?: model.position
    val duration = model.duration
    val part = if (duration > 0) (at.toFloat() / duration).coerceIn(0f, 1f) else 0f
    val loaded = if (duration > 0) (model.buffered.toFloat() / duration).coerceIn(0f, 1f) else 0f
    var width by remember { mutableIntStateOf(0) }
    var focused by remember { mutableStateOf(false) }
    val keys = remember { Keys() }
    val parts = remember(model.chapters, duration) { barParts(model.chapters.map { it.startSecs }, duration) }
    Column {
        model.aim?.let { aim ->
            val picture = remember(aim) { model.pictureAt(aim) }
            val shown = if (isTv) 224.dp else 168.dp
            Column(
                Modifier.offset {
                    val wide = shown.roundToPx()
                    IntOffset((part * width - wide / 2f).roundToInt().coerceIn(0, (width - wide).coerceAtLeast(0)), 0)
                }.width(shown).padding(bottom = if (isTv) 8.dp else 0.dp),
                Arrangement.spacedBy(6.dp),
                Alignment.CenterHorizontally,
            ) {
                picture?.let { SeekPreview(it, Modifier.fillMaxWidth()) }
                Column(
                    Modifier.background(OnVideo, CardShape).padding(horizontal = 12.dp, vertical = 5.dp), horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Label(listOfNotNull(clock(aim), way?.let(::signed)).joinToString("  "), style = fonts.label)
                    model.chapterAt(aim)?.takeIf { model.chapters.size > 1 }?.let { Label(it.name, style = fonts.small, color = colors.textSecondary) }
                }
            }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            // On a phone the times stand above the bar.
            if (isTv) Label(clock(at), style = fonts.label)
            Box(
                Modifier
                    .weight(1f)
                    // Taller than it looks, for fingers.
                    .height(if (isTv) 28.dp else 40.dp)
                    .onSizeChanged { width = it.width }
                    .semantics {
                        contentDescription = tr("Position")
                        stateDescription = trf("{} of {}", clock(at), clock(duration))
                        progressBarRangeInfo = ProgressBarRangeInfo(part, 0f..1f)
                        setProgress {
                            model.aimAt((it * duration).toLong())
                            model.land()
                            true
                        }
                    }
                    .pointerInput(model) {
                        awaitEachGesture {
                            fun aim(x: Float) = model.aimAt((x / size.width * model.duration).toLong())
                            val down = awaitFirstDown()
                            // The system may take the finger away.
                            var finished = false
                            try {
                                aim(down.position.x)
                                finished = drag(down.id) {
                                    // Far from the bar it is called off. A swipe that leaves the app ends there too.
                                    if (abs(it.position.y - size.height / 2f) < Away.toPx()) aim(it.position.x) else model.forgetAim()
                                    it.consume()
                                }
                            } finally {
                                if (finished) model.land() else model.forgetAim()
                            }
                        }
                    }
                    .onFocusChanged { focused = it.isFocused }
                    .onPreviewKeyEvent { event ->
                        keys.handle(event) { key, held ->
                            when (key) {
                                Key.DirectionRight -> model.step(1, held)
                                Key.DirectionLeft -> model.step(-1, held)
                                Key.DirectionCenter, Key.Enter -> once(held) { model.togglePause() }
                                else -> false
                            }
                        }
                    }
                    .focusable()
                    .drawBehind {
                        val large = focused || model.aim != null
                        val thick = (if (large) 5.dp else 3.dp).toPx()
                        val gap = if (parts.size > 1) 2.dp.toPx() else 0f
                        fun line(to: Float, color: Color) = parts.forEach { (from, until) ->
                            val end = minOf(to, until)
                            if (end <= from) return@forEach
                            val right = size.width * end - if (end == until && until < 1f) gap else 0f
                            val left = size.width * from
                            if (right > left) {
                                drawRoundRect(color, Offset(left, (size.height - thick) / 2), Size(right - left, thick), CornerRadius(thick / 2))
                            }
                        }
                        line(1f, Color(0x4DFFFFFF))
                        line(loaded, Color(0x66FFFFFF))
                        line(part, Color.White)
                        drawCircle(Color.White, (if (large) 8.dp else 5.dp).toPx(), Offset(size.width * part, size.height / 2))
                    },
            )
            if (isTv) Label(clock(duration), style = fonts.label, color = colors.textSecondary)
        }
    }
}

private val Away = 96.dp

/** The parts of the time bar, one for each chapter, as shares of its length. */
internal fun barParts(starts: List<Double>, duration: Long): List<Pair<Float, Float>> {
    val inside = starts.map { (it * 1000 / duration).toFloat() }.filter { it > 0f && it < 1f }.distinct().sorted()
    // With this many there would be more gaps than bar.
    if (duration <= 0 || inside.size > MOST_PARTS) return listOf(0f to 1f)
    return (listOf(0f) + inside + 1f).zipWithNext()
}

private const val MOST_PARTS = 60

/** Loads the pictures for seeking around the present position, and soon the next, so a swipe already shows them. */
@Composable
private fun SheetsAhead(model: PlayerModel) {
    val context = LocalContext.current
    LaunchedEffect(model, model.complete) {
        if (!model.complete) return@LaunchedEffect
        fun sheet(check: Long) = model.pictureAt(check * SHEET_CHECK)?.sheet
        snapshotFlow { model.position / SHEET_CHECK }.map { sheet(it) to sheet(it + SHEETS_LOOK) }.distinctUntilChanged().collect { (here, soon) ->
            here?.let { SingletonImageLoader.get(context).enqueue(sheetRequest(context, it)) }
            // A sheet takes much memory, so the next one waits on the disk.
            if (soon != here) context.fetchAhead(soon)
        }
    }
}

private const val SHEET_CHECK = 10_000L

/** So many checks ahead. */
private const val SHEETS_LOOK = 3

private fun sheetRequest(context: Context, sheet: String) = ImageRequest.Builder(context).data(sheet).size(PictureSize.ORIGINAL).build()

/** One picture out of a sheet of many. */
@Composable
private fun SeekPreview(picture: SeekPicture, modifier: Modifier) {
    val context = LocalContext.current
    val sheet by produceState<Pair<String, Bitmap>?>(null, picture.sheet) {
        val image = SingletonImageLoader.get(context).execute(sheetRequest(context, picture.sheet)).image as? BitmapImage
        value = image?.let { picture.sheet to it.bitmap }
    }
    val (width, height) = picture.width.toInt() to picture.height.toInt()
    Box(modifier.clip(CardShape).background(Color(0xFF17171A)).border(1.dp, Color(0x40FFFFFF), CardShape)) {
        Spacer(Modifier.fillMaxWidth().aspectRatio(width.toFloat() / height))
        val (from, bitmap) = sheet ?: return@Box
        val corner = IntOffset(picture.column.toInt() * width, picture.row.toInt() * height)
        // The last sheet can be shorter than the others.
        if (from != picture.sheet || corner.x + width > bitmap.width || corner.y + height > bitmap.height) return@Box
        Image(
            remember(bitmap, corner) { BitmapPainter(bitmap.asImageBitmap(), corner, IntSize(width, height)) },
            contentDescription = null, Modifier.matchParentSize(),
        )
    }
}

/** Something to skip, or the next episode. */
@Composable
private fun Offer(model: PlayerModel, cue: PlayCue, modifier: Modifier) = Row(
    Modifier.background(OnVideo, CircleShape), verticalAlignment = Alignment.CenterVertically,
) {
    when (cue) {
        is PlayCue.Skip -> PillButton(cue.label, { model.pass(cue.toSecs) }, modifier, R.drawable.ic_skip_forward)
        is PlayCue.Skipped -> PillButton("${cue.label} • ${tr("Watch it")}", { model.goTo(cue.backToSecs) }, modifier, R.drawable.ic_rotate_ccw)
        is PlayCue.UpNext -> {
            val name = cue.startsIn?.let { trf("Next episode in {} s", ceil(it).toInt()) } ?: tr("Next episode")
            PillButton(name, model::playNext, modifier, R.drawable.ic_skip_forward)
            PlainButton(R.drawable.ic_x, tr("Not now"), model::stay)
        }
    }
}

/** A list at the side of the video. */
@Composable
private fun SidePanel(open: Boolean, state: LazyListState = rememberLazyListState(), lines: LazyListScope.() -> Unit) = LazyColumn(
    Modifier
        .fillMaxHeight()
        .width(if (sizes.isTv) 380.dp else 320.dp)
        .background(Color(0xE617171A))
        .windowInsetsPadding(WindowInsets.displayCutout)
        // The arrows stay inside. Closing it gives the focus back while it is still fading out.
        .focusProperties { onExit = { if (open) cancelFocusChange() } }
        .focusGroup(),
    state,
    contentPadding = PaddingValues(horizontal = 14.dp, vertical = if (sizes.isTv) 28.dp else 10.dp),
    content = lines,
)

private fun LazyListScope.heading(text: String) = item(text) {
    Label(text, Modifier.padding(start = 12.dp, top = 14.dp, bottom = 6.dp), fonts.label, colors.textMuted)
}

@Composable
private fun ChapterPanel(model: PlayerModel, open: Boolean, first: Modifier, onClose: () -> Unit) {
    val chapters = model.chapters
    val now by remember(chapters) { derivedStateOf { chapters.indexOf(model.chapterAt(model.position)) } }
    // It opens at the chapter that is playing, which then stays the one with the focus.
    val start = remember { now.coerceAtLeast(0) }
    SidePanel(open, rememberLazyListState(start)) {
        heading(tr("Chapters"))
        itemsIndexed(chapters) { i, it ->
            Line(it.name, i == now, if (i == start) first else Modifier, clock((it.startSecs * 1000).toLong())) {
                onClose()
                model.goTo(it.startSecs)
            }
        }
    }
}

@Composable
private fun TrackPanel(model: PlayerModel, open: Boolean, first: Modifier, onClose: () -> Unit) {
    val playing = model.playing ?: return
    val stream = model.stream ?: return
    fun pick(audio: Int?, subtitle: Int?, drawn: Boolean = false) {
        onClose()
        model.pick(audio, subtitle, drawn)
    }
    SidePanel(open) {
        if (playing.audio.isNotEmpty()) heading(tr("Sound"))
        items(playing.audio, { "sound/${it.index}" }) {
            val chosen = it.index == stream.audio
            Line(it.name, chosen, if (chosen) first else Modifier) { pick(it.index, stream.subtitle, stream.drawn) }
        }
        heading(tr("Subtitles"))
        item("off") {
            Line(tr("Off"), stream.subtitle == null, if (stream.audio == null) first else Modifier) { pick(stream.audio, null) }
        }
        items(playing.subtitles, { "subtitle/${it.index}" }) {
            Line(it.name, it.index == stream.subtitle) { pick(stream.audio, it.index) }
        }
        if (BuildConfig.TEST_SERVERS.isNotEmpty() && stream.subtitle != null) {
            heading("For testing")
            item("drawn") {
                Line("Have the server draw them", stream.drawn) { pick(stream.audio, stream.subtitle, !stream.drawn) }
            }
        }
    }
}

@Composable
private fun Line(name: String, chosen: Boolean, modifier: Modifier = Modifier, detail: String = "", onClick: () -> Unit) = Row(
    modifier.semantics { selected = chosen }.pressable(CardShape, onClick, grow = 1f).fillMaxWidth().heightIn(min = 44.dp)
        .padding(horizontal = 12.dp, vertical = 6.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Box(Modifier.size(18.dp)) { if (chosen) Glyph(R.drawable.ic_check, colors.text) }
    Label(name, Modifier.weight(1f), fonts.label, if (chosen) colors.text else colors.textSecondary, 2)
    if (detail.isNotEmpty()) Label(detail, style = fonts.small, color = colors.textMuted)
}

internal fun clock(millis: Long): String {
    val secs = millis / 1000
    val (hours, minutes) = secs / 3600 to secs / 60 % 60
    val rest = "%02d".format(secs % 60)
    return if (hours > 0) "$hours:${"%02d".format(minutes)}:$rest" else "$minutes:$rest"
}
