package io.github.denindavis01.crustyfin.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.withResumed
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.Shown
import io.github.denindavis01.crustyfin.core.PlayTrack
import io.github.denindavis01.crustyfin.core.RemotePlaying
import io.github.denindavis01.crustyfin.core.RemoteTracks
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.clock
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlin.math.abs
import kotlin.math.roundToInt

/** One press of the phone's volume buttons, in percent. */
private const val VOLUME_STEP = 5

/** This far from a bar, dragging is called off. */
private val Away = 96.dp

private enum class Opened { NONE, DEVICES, TRACKS, MORE }

/** The buttons for what another device plays. */
@Composable
fun RemoteScreen(model: RemoteModel, core: AppCore) {
    val navigator = LocalNavigator.current
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(model) {
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) { model.watch() }
    }
    // While it fades out, the page of another device may be open already.
    LaunchedEffect(model.closed) { if (model.closed) owner.lifecycle.withResumed { navigator.closeRemote() } }
    var opened by remember { mutableStateOf(Opened.NONE) }
    val way = model.onItsWay
    val playing = model.playing.takeIf { way == null && model.doing == Doing.PLAYS }
    val controlled = playing?.takeIf { it.controllable }
    // Without a volume to change there, the buttons are for the phone.
    val hasVolume = controlled?.volume != null
    LifecycleResumeEffect(model, hasVolume) {
        val keys: (Boolean) -> Unit = { up -> model.volumeBy(if (up) VOLUME_STEP else -VOLUME_STEP) }
        if (hasVolume) core.devices.volumeKeys = keys
        onPauseOrDispose { if (core.devices.volumeKeys === keys) core.devices.volumeKeys = null }
    }
    // What a menu was about is gone.
    LaunchedEffect(controlled == null, playing?.item) { opened = Opened.NONE }

    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val sideways = maxWidth > maxHeight && maxHeight < 600.dp
        Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
            Top(model, controlled, onDevices = { opened = Opened.DEVICES }, onMore = { opened = Opened.MORE })
            val below: @Composable () -> Unit = {
                if (controlled != null) Controls(model, controlled, onTracks = { opened = Opened.TRACKS }) else Instead(model)
            }
            val title = model.title.takeIf { model.doing != Doing.NOTHING && model.doing != Doing.GONE || way != null }
            if (sideways) {
                Row(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp), Arrangement.spacedBy(24.dp), Alignment.CenterVertically) {
                    title?.let { Poster(it, Modifier.fillMaxHeight()) }
                    Column(
                        Modifier.weight(1f).verticalScroll(rememberScrollState()),
                        Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally,
                    ) {
                        title?.let { Words(it) }
                        below()
                    }
                }
            } else {
                Column(
                    Modifier.weight(1f).widthIn(max = 480.dp).fillMaxWidth().padding(bottom = 16.dp),
                    Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
                ) {
                    title?.let {
                        // It gives way on a short screen.
                        Box(Modifier.weight(1f, fill = false).padding(horizontal = 48.dp, vertical = 8.dp), Alignment.Center) { Poster(it) }
                        Words(it)
                    }
                    below()
                }
            }
        }
    }

    val close = { opened = Opened.NONE }
    if (controlled == null) return
    when (opened) {
        Opened.NONE -> {}
        Opened.DEVICES -> {
            val devices = devicesFor(core, controlled.item)
            val movable = !controlled.isChannel
            PlayOnDialog(
                devices, model.id, close,
                here = {
                    navigator.back()
                    navigator.play(PlayOrder(controlled.item, takenFrom = model.id))
                }.takeIf { movable },
                onOther = navigator::remote,
                onDevice = model::moveTo.takeIf { movable },
            )
        }
        Opened.TRACKS -> model.tracks?.let { TracksDialog(it, controlled, model, close) }
        Opened.MORE -> MenuDialog(model.name, close) { first ->
            MenuLine(tr("Full screen"), first, R.drawable.ic_maximize2) {
                close()
                model.toggleFullscreen()
            }
            MenuLine(tr("Stop"), icon = R.drawable.ic_square_filled) {
                close()
                model.stop()
            }
        }
    }
}

/** Back, the device, and what isn't needed often. Without [playing] there is nothing to choose. */
@Composable
private fun Top(model: RemoteModel, playing: RemotePlaying?, onDevices: () -> Unit, onMore: () -> Unit) {
    val navigator = LocalNavigator.current
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        RoundButton(R.drawable.ic_arrow_left, tr("Back"), { navigator.back() })
        Box(Modifier.weight(1f), Alignment.Center) {
            val others = model.others
            if (playing != null && (!playing.isChannel || others)) {
                PillButton(model.name, onDevices, Modifier.semantics { stateDescription = tr("Play on") }, R.drawable.ic_monitor, after = R.drawable.ic_chevron_down)
            } else {
                Label(model.name, style = fonts.label)
            }
        }
        when {
            playing == null -> Box(Modifier.size(sizes.button + 6.dp))
            playing.canFullscreen -> RoundButton(R.drawable.ic_more_vertical, tr("More"), onMore)
            else -> RoundButton(R.drawable.ic_square_filled, tr("Stop"), model::stop)
        }
    }
}

@Composable
private fun Poster(title: Shown, modifier: Modifier = Modifier) =
    Picture(title.poster, 280.dp, modifier.aspectRatio(2f / 3f, matchHeightConstraintsFirst = true).clip(CardShape), missing = R.drawable.ic_film)

@Composable
private fun Words(title: Shown) = Column(
    Modifier.fillMaxWidth().padding(horizontal = 24.dp), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally,
) {
    if (title.subtitle.isNotEmpty()) Label(title.subtitle, style = fonts.label, color = colors.textSecondary, align = TextAlign.Center)
    Label(title.title, style = fonts.title, lines = 2, align = TextAlign.Center)
}

/** In place of the buttons, when there is nothing they could do. */
@Composable
private fun Instead(model: RemoteModel) {
    val way = model.onItsWay
    val doing = model.doing
    val text = when {
        way != null -> if (way.from != null) trf("Moving to {}…", model.name) else trf("Starting on {}…", model.name)
        doing == Doing.PLAYS -> tr("Playing in another player")
        doing == Doing.BETWEEN_EPISODES -> tr("Waiting for the next episode")
        doing == Doing.NOTHING -> tr("Nothing is playing")
        doing == Doing.GONE -> trf("{} isn't there any more", model.name)
        else -> null
    }
    Column(
        Modifier.fillMaxWidth().heightIn(min = 200.dp).padding(24.dp), Arrangement.spacedBy(16.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
    ) {
        if (way != null || doing == Doing.ASKING || doing == Doing.BETWEEN_EPISODES) {
            CircularProgressIndicator(Modifier.size(28.dp), colors.textSecondary, strokeWidth = 3.dp)
        }
        text?.let { Label(it, color = colors.textSecondary, lines = 3, align = TextAlign.Center) }
        if (way != null) PillButton(if (way.from != null) tr("Cancel") else tr("Stop"), model::callOff)
    }
}

@Composable
private fun Controls(model: RemoteModel, playing: RemotePlaying, onTracks: () -> Unit) = Column(
    Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally,
) {
    val seeks = playing.canSeek && !playing.isChannel
    if (seeks && playing.durationSecs > 0) SeekBar(model, playing)
    // Each keeps its place when another is left out.
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        val tracks = model.tracks
        Place(52.dp, tracks != null && tracks.audio.size + tracks.subtitles.size > 0) {
            Bare(R.drawable.ic_subtitles, tr("Sound and subtitles"), 24.dp, onTracks)
        }
        Place(60.dp, seeks) { Bare(R.drawable.ic_rewind_10, tr("Back 10 seconds"), 34.dp) { model.skip(forward = false) } }
        val (icon, name) = if (playing.paused) R.drawable.ic_play_filled to tr("Play") else R.drawable.ic_pause to tr("Pause")
        Box(
            Modifier.semantics {
                role = Role.Button
                contentDescription = name
            }.pressable(CircleShape, model::togglePause).size(76.dp).background(colors.accent, CircleShape),
            Alignment.Center,
        ) { Glyph(icon, colors.onAccent, 30.dp) }
        Place(60.dp, seeks) { Bare(R.drawable.ic_forward_10, tr("Forward 10 seconds"), 34.dp) { model.skip(forward = true) } }
        Place(52.dp, playing.isEpisode) { Bare(R.drawable.ic_skip_forward, tr("Next episode"), 24.dp, model::next) }
    }
    playing.volume?.let { volume ->
        // Before it was dragged.
        var before by remember { mutableStateOf<Int?>(null) }
        fun set(part: Float?) = model.setVolume(part?.let { (it * 100).roundToInt() } ?: before ?: volume)
        Row(Modifier.fillMaxWidth().padding(start = 14.dp, end = 24.dp, top = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            Box(Modifier.size(48.dp)) {
                Bare(
                    if (playing.muted) R.drawable.ic_volume_x else R.drawable.ic_volume, if (playing.muted) tr("Turn the sound on") else tr("Mute"),
                    22.dp, model::toggleMute,
                )
            }
            DragBar(
                volume / 100f, tr("Volume"), "$volume %", Modifier.weight(1f), dimmed = playing.muted,
                onDrag = {
                    if (before == null) before = volume
                    set(it)
                },
                onDone = {
                    set(it)
                    before = null
                },
            )
        }
    }
}

/** The times stand above the bar, where the thumb doesn't cover them. */
@Composable
private fun SeekBar(model: RemoteModel, playing: RemotePlaying) = Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp)) {
    val length = playing.durationSecs
    var aim by remember { mutableStateOf<Float?>(null) }
    val part = aim ?: (model.position / length).toFloat().coerceIn(0f, 1f)
    fun time(part: Float) = clock((part * length * 1000).toLong())
    val (at, end) = (if (aim == null) clock((model.position * 1000).toLong()) else time(part)) to time(1f)
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
        Label(at, style = fonts.small, color = if (aim == null) colors.textSecondary else colors.text)
        Label(end, style = fonts.small, color = colors.textSecondary)
    }
    DragBar(part, tr("Position"), trf("{} of {}", at, end), onDrag = { aim = it }, onDone = { to ->
        aim = null
        to?.let { model.seekTo(it * length) }
    })
}

@Composable
private fun Place(size: Dp, shown: Boolean, button: @Composable () -> Unit) = Box(Modifier.size(size)) { if (shown) button() }

/** Only its icon, in the whole of its place. */
@Composable
private fun Bare(@DrawableRes icon: Int, description: String, size: Dp, onClick: () -> Unit) = Box(
    Modifier.semantics {
        role = Role.Button
        contentDescription = description
    }.pressable(CircleShape, onClick).fillMaxSize(),
    Alignment.Center,
) { Glyph(icon, colors.text, size) }

/**
 * A bar to drag. A tap does nothing, as it may have been meant for a button. [onDrag] and [onDone] are told where the
 * finger is, and null when it went far away, which calls it off.
 */
@Composable
private fun DragBar(
    part: Float,
    description: String,
    state: String,
    modifier: Modifier = Modifier,
    dimmed: Boolean = false,
    onDrag: (Float?) -> Unit,
    onDone: (Float?) -> Unit,
) {
    val drags by rememberUpdatedState(onDrag)
    val done by rememberUpdatedState(onDone)
    var dragged by remember { mutableStateOf(false) }
    val (rest, ink) = colors.textFaint to if (dimmed) colors.textMuted else colors.text
    Box(
        modifier
            .fillMaxWidth()
            // Taller than it looks, for fingers.
            .height(44.dp)
            // At its ends the thumb is where the system's swipe back begins.
            .systemGestureExclusion()
            .semantics {
                contentDescription = description
                stateDescription = state
                progressBarRangeInfo = ProgressBarRangeInfo(part, 0f..1f)
                setProgress {
                    done(it)
                    true
                }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val start = awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> change.consume() } ?: return@awaitEachGesture
                    var at: Float? = null
                    fun follow(x: Float, y: Float) {
                        at = (x / size.width).coerceIn(0f, 1f).takeIf { abs(y - size.height / 2f) < Away.toPx() }
                        drags(at)
                    }
                    var finished = false
                    try {
                        dragged = true
                        follow(start.position.x, start.position.y)
                        finished = drag(start.id) {
                            follow(it.position.x, it.position.y)
                            it.consume()
                        }
                    } finally {
                        dragged = false
                        // The system may take the finger away.
                        done(at.takeIf { finished })
                    }
                }
            }
            .drawBehind {
                val thick = (if (dragged) 6.dp else 4.dp).toPx()
                fun line(to: Float, color: Color) =
                    drawRoundRect(color, Offset(0f, (size.height - thick) / 2), Size(size.width * to, thick), CornerRadius(thick / 2))
                line(1f, rest)
                line(part, ink)
                drawCircle(ink, (if (dragged) 9.dp else 7.dp).toPx(), Offset(size.width * part, size.height / 2))
            },
    )
}

/** The device's sound and subtitles, as in the phone's own player. */
@Composable
private fun TracksDialog(tracks: RemoteTracks, playing: RemotePlaying, model: RemoteModel, onClose: () -> Unit) {
    var sounds by remember { mutableStateOf(tracks.subtitles.isEmpty()) }
    MenuDialog(tr("Sound and subtitles"), onClose, scrolls = false) { first ->
        if (tracks.audio.isNotEmpty() && tracks.subtitles.isNotEmpty()) {
            Row(Modifier.padding(horizontal = 6.dp).padding(bottom = 6.dp)) {
                Chip(tr("Subtitles"), !sounds, { sounds = false })
                Chip(tr("Sound"), sounds, { sounds = true })
            }
        }
        @Composable
        fun Line(track: PlayTrack, chosen: Boolean, pick: () -> Unit) = MenuLine(track.name, detail = track.detail.ifEmpty { null }, chosen = chosen) {
            onClose()
            pick()
        }
        LazyColumn(Modifier.heightIn(max = 420.dp)) {
            if (sounds) {
                items(tracks.audio) { Line(it, it.index == playing.audio) { model.pickSound(it.index) } }
            } else {
                item {
                    MenuLine(tr("Off"), first, chosen = playing.subtitles == -1) {
                        onClose()
                        model.pickSubtitles(null)
                    }
                }
                items(tracks.subtitles) { Line(it, it.index == playing.subtitles) { model.pickSubtitles(it.index) } }
            }
        }
    }
}
