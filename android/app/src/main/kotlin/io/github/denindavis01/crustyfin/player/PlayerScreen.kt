package io.github.denindavis01.crustyfin.player

import android.graphics.Bitmap
import android.os.Build
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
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
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import io.github.denindavis01.crustyfin.ui.CardShape
import io.github.denindavis01.crustyfin.ui.Glyph
import io.github.denindavis01.crustyfin.ui.Label
import io.github.denindavis01.crustyfin.ui.Messages
import io.github.denindavis01.crustyfin.ui.Notice
import io.github.denindavis01.crustyfin.ui.PillButton
import io.github.denindavis01.crustyfin.ui.RoundButton
import io.github.denindavis01.crustyfin.ui.colors
import io.github.denindavis01.crustyfin.ui.fonts
import io.github.denindavis01.crustyfin.ui.pressable
import io.github.denindavis01.crustyfin.ui.sizes
import io.github.denindavis01.crustyfin.ui.take
import kotlin.math.ceil
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

private const val STEP = 10_000L
private const val CONTROLS_STAY = 4_000L
private const val LOCK_STAYS = 3_000L

/** Keys that the locked screen keeps to itself. Those for playing, as on a headset, still work. */
private val Steering = setOf(
    Key.Spacebar, Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight,
)

/** What has the focus when a remote is used. */
private enum class Place { ROOT, CONTROLS, CUE, PANEL, PROBLEM, LOCK }

@Composable
fun PlayerScreen(model: PlayerModel, core: AppCore) {
    val isTv = sizes.isTv
    var controls by remember { mutableStateOf(false) }
    var panel by remember { mutableStateOf(false) }
    // Each key or tap keeps the controls a little longer.
    var touched by remember { mutableIntStateOf(0) }
    val problem = model.problem
    var locked by rememberSaveable { mutableStateOf(false) }
    // Each try to use the locked screen shows how to unlock it.
    var tries by remember { mutableIntStateOf(0) }
    val shut = locked && problem == null
    val offered = model.cue?.takeIf { !shut && (it !is PlayCue.Skip || it.fresh || controls) }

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
    LaunchedEffect(controls, touched, model.paused, model.aim != null, panel) {
        if (controls && !model.paused && model.aim == null && !panel) {
            delay(CONTROLS_STAY)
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
        model.Picture(Modifier.fillMaxSize(), raised = controls || model.aim != null)
        val swipes = if (isTv) null else rememberSwipes(model)
        if (swipes != null && problem == null) {
            val shown by rememberUpdatedState(controls)
            Box(
                Modifier.fillMaxSize().pointerInput(Unit) {
                    detectTapGestures(
                        onDoubleTap = {
                            when {
                                it.x < size.width / 3f -> model.aimBy(-STEP)
                                it.x > size.width * 2 / 3f -> model.aimBy(STEP)
                                else -> model.togglePause()
                            }
                        },
                        onTap = {
                            touched++
                            controls = !shown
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
        if (model.waiting) CircularProgressIndicator(Modifier.align(Alignment.Center).size(44.dp), Color.White, strokeWidth = 3.dp)

        AnimatedVisibility(controls, Modifier.fillMaxSize(), fadeIn(), fadeOut()) {
            Box(Modifier.fillMaxSize().background(Scrim)) {
                TopLine(model, onPanel = { panel = true }, onLock = { locked = true; controls = false })
                if (!isTv && !model.waiting) {
                    Row(Modifier.align(Alignment.Center), Arrangement.spacedBy(36.dp), Alignment.CenterVertically) {
                        val dark = Modifier.background(Color(0x80000000), CircleShape)
                        RoundButton(R.drawable.ic_rewind_10, tr("Back 10 seconds"), { touched++; model.aimBy(-STEP) }, dark)
                        PauseButton(model, dark.focusRequester(at(Place.CONTROLS)))
                        RoundButton(R.drawable.ic_forward_10, tr("Forward 10 seconds"), { touched++; model.aimBy(STEP) }, dark)
                    }
                }
            }
        }
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().windowInsetsPadding(WindowInsets.displayCutout)
                .padding(sizes.sideMargin, if (isTv) 28.dp else 14.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            offered?.let { Box(Modifier.align(Alignment.End)) { Offer(model, it, Modifier.focusRequester(at(Place.CUE))) } }
            AnimatedVisibility(controls || model.aim != null, enter = fadeIn(), exit = fadeOut()) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SeekBar(model)
                    if (isTv && controls) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            PauseButton(model, Modifier.focusRequester(at(Place.CONTROLS)))
                            model.next?.let { RoundButton(R.drawable.ic_skip_forward, tr("Next episode"), model::playNext) }
                            RoundButton(R.drawable.ic_subtitles, tr("Sound and subtitles"), { panel = true })
                        }
                    }
                }
            }
        }
        AnimatedVisibility(panel, Modifier.align(Alignment.CenterEnd), fadeIn(), fadeOut()) {
            TrackPanel(model, panel, Modifier.focusRequester(at(Place.PANEL))) { panel = false }
        }
        if (panel && !isTv) {
            // A tap beside the panel closes it.
            Box(Modifier.fillMaxHeight().fillMaxWidth(0.5f).pointerInput(Unit) { detectTapGestures { panel = false } })
        }
        swipes?.let { SwipeSays(it, Modifier.padding(top = if (controls) 84.dp else 28.dp)) }
        if (shut) Locked(tries, Modifier.focusRequester(at(Place.LOCK)), onTry = { tries++ }, onUnlock = { locked = false; controls = true })
        Messages(core)
    }
}

private val Scrim = Brush.verticalGradient(
    0f to Color(0xB3000000), 0.3f to Color(0x33000000), 0.6f to Color(0x33000000), 1f to Color(0xCC000000),
)

/** Behind something to choose that is drawn straight over the video. */
private val OnVideo = Color(0xF01E1E21)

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

/** One button for both, so it keeps the focus. */
@Composable
private fun PauseButton(model: PlayerModel, modifier: Modifier) {
    val (icon, name) = if (model.paused) R.drawable.ic_play_filled to tr("Play") else R.drawable.ic_pause to tr("Pause")
    RoundButton(icon, name, model::togglePause, modifier)
}

@Composable
private fun BoxScope.TopLine(model: PlayerModel, onPanel: () -> Unit, onLock: () -> Unit) {
    val playing = model.playing ?: return
    Row(
        Modifier.align(Alignment.TopStart).fillMaxWidth().windowInsetsPadding(WindowInsets.displayCutout)
            .padding(horizontal = sizes.sideMargin, vertical = if (sizes.isTv) 28.dp else 14.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        if (!sizes.isTv) RoundButton(R.drawable.ic_arrow_left, tr("Back"), model::close)
        Column(Modifier.weight(1f)) {
            Label(playing.title, style = if (sizes.isTv) fonts.title else fonts.section)
            if (playing.subtitle.isNotEmpty()) Label(playing.subtitle, color = colors.textSecondary)
        }
        if (!sizes.isTv) {
            model.next?.let { RoundButton(R.drawable.ic_skip_forward, tr("Next episode"), model::playNext) }
            RoundButton(R.drawable.ic_lock, tr("Lock the screen"), onLock)
            RoundButton(R.drawable.ic_subtitles, tr("Sound and subtitles"), onPanel)
        }
    }
}

/** Takes every touch, so none does anything by accident. A tap shows the way out for a moment. */
@Composable
private fun BoxScope.Locked(tries: Int, button: Modifier, onTry: () -> Unit, onUnlock: () -> Unit) {
    var shown by remember { mutableStateOf(true) }
    LaunchedEffect(tries) {
        shown = true
        delay(LOCK_STAYS)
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
        button.align(Alignment.BottomCenter).padding(bottom = 40.dp).alpha(alpha).background(OnVideo, CircleShape), R.drawable.ic_lock_open,
    )
}

/** Where the video is, and where a seek will go, with a picture of it. */
@Composable
private fun SeekBar(model: PlayerModel) {
    val isTv = sizes.isTv
    val at = model.aim ?: model.position
    val duration = model.duration
    val part = if (duration > 0) (at.toFloat() / duration).coerceIn(0f, 1f) else 0f
    val loaded = if (duration > 0) (model.buffered.toFloat() / duration).coerceIn(0f, 1f) else 0f
    var width by remember { mutableIntStateOf(0) }
    var focused by remember { mutableStateOf(false) }
    val keys = remember { Keys() }
    Column {
        model.aim?.let { aim ->
            val picture = remember(aim) { model.pictureAt(aim) } ?: return@let
            val shown = if (isTv) 224.dp else 168.dp
            Box(
                Modifier.offset {
                    val wide = shown.roundToPx()
                    IntOffset((part * width - wide / 2f).roundToInt().coerceIn(0, (width - wide).coerceAtLeast(0)), 0)
                }.padding(bottom = 8.dp),
            ) { SeekPreview(picture, Modifier.width(shown)) }
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Label(clock(at), style = fonts.label)
            Box(
                Modifier
                    .weight(1f)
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
                            aim(down.position.x)
                            drag(down.id) {
                                aim(it.position.x)
                                it.consume()
                            }
                            model.land()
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
                        val thick = (if (focused || model.aim != null) 6.dp else 4.dp).toPx()
                        fun line(to: Float, color: Color) = drawRoundRect(
                            color, Offset(0f, (size.height - thick) / 2), Size(size.width * to, thick), CornerRadius(thick / 2),
                        )
                        line(1f, Color(0x4DFFFFFF))
                        line(loaded, Color(0x66FFFFFF))
                        line(part, Color.White)
                        val knob = (if (focused || model.aim != null) 9.dp else 6.dp).toPx()
                        drawCircle(Color.White, knob, Offset(size.width * part, size.height / 2))
                    },
            )
            Label(clock(duration), style = fonts.label, color = colors.textSecondary)
        }
    }
}

/** One picture out of a sheet of many. */
@Composable
private fun SeekPreview(picture: SeekPicture, modifier: Modifier) {
    val context = LocalContext.current
    val sheet by produceState<Pair<String, Bitmap>?>(null, picture.sheet) {
        val request = ImageRequest.Builder(context).data(picture.sheet).size(PictureSize.ORIGINAL).build()
        val image = SingletonImageLoader.get(context).execute(request).image as? BitmapImage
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
private fun Offer(model: PlayerModel, cue: PlayCue, modifier: Modifier) = when (cue) {
    is PlayCue.Skip -> PillButton(cue.label, { model.goTo(cue.toSecs) }, modifier, R.drawable.ic_skip_forward, filled = true)
    is PlayCue.Skipped -> Box(Modifier.background(OnVideo, CircleShape)) {
        PillButton("${cue.label} • ${tr("Watch it")}", { model.goTo(cue.backToSecs) }, modifier, R.drawable.ic_rotate_ccw)
    }
    is PlayCue.UpNext -> Column(
        Modifier.widthIn(max = 380.dp).background(OnVideo, CardShape).border(1.dp, colors.border, CardShape).padding(16.dp),
        Arrangement.spacedBy(4.dp),
    ) {
        Label(
            cue.startsIn?.let { trf("Next episode in {} s", ceil(it).toInt()) } ?: tr("Next episode"),
            style = fonts.small, color = colors.textSecondary)
        model.next?.let { Label(it.title, style = fonts.section) }
        Row(Modifier.offset(x = (-3).dp).padding(top = 6.dp), Arrangement.spacedBy(4.dp)) {
            PillButton(tr("Play now"), model::playNext, modifier, R.drawable.ic_play_filled, filled = true)
            PillButton(tr("Not now"), model::stay)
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
    fun LazyListScope.heading(text: String) = item(text) {
        Label(text, Modifier.padding(start = 12.dp, top = 14.dp, bottom = 6.dp), fonts.label, colors.textMuted)
    }
    LazyColumn(
        Modifier
            .fillMaxHeight()
            .width(if (sizes.isTv) 380.dp else 340.dp)
            .background(Color(0xF517171A))
            .windowInsetsPadding(WindowInsets.displayCutout)
            // The arrows stay inside. Closing it gives the focus back while it is still fading out.
            .focusProperties { onExit = { if (open) cancelFocusChange() } }
            .focusGroup(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = if (sizes.isTv) 28.dp else 10.dp),
    ) {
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
private fun Line(name: String, chosen: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) = Row(
    modifier.semantics { selected = chosen }.pressable(CardShape, onClick, grow = 1f).fillMaxWidth().heightIn(min = 44.dp)
        .padding(horizontal = 12.dp, vertical = 6.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    Box(Modifier.size(18.dp)) { if (chosen) Glyph(R.drawable.ic_check, colors.text) }
    Label(name, style = fonts.label, color = if (chosen) colors.text else colors.textSecondary, lines = 2)
}

internal fun clock(millis: Long): String {
    val secs = millis / 1000
    val (hours, minutes) = secs / 3600 to secs / 60 % 60
    val rest = "%02d".format(secs % 60)
    return if (hours > 0) "$hours:${"%02d".format(minutes)}:$rest" else "$minutes:$rest"
}
