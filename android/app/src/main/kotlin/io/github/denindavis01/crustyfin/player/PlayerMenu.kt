package io.github.denindavis01.crustyfin.player

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.ui.CardShape
import io.github.denindavis01.crustyfin.ui.Chip
import io.github.denindavis01.crustyfin.ui.Glyph
import io.github.denindavis01.crustyfin.ui.Label
import io.github.denindavis01.crustyfin.ui.Pinned
import io.github.denindavis01.crustyfin.ui.colors
import io.github.denindavis01.crustyfin.ui.devicesFor
import io.github.denindavis01.crustyfin.ui.fonts
import io.github.denindavis01.crustyfin.ui.inOrder
import io.github.denindavis01.crustyfin.ui.pressable
import io.github.denindavis01.crustyfin.ui.remark
import io.github.denindavis01.crustyfin.ui.sizes
import io.github.denindavis01.crustyfin.ui.take
import io.github.denindavis01.crustyfin.ui.thisDevice
import kotlinx.coroutines.flow.first

/** What can be chosen in the menu for sound and subtitles. */
internal enum class Tab { SUBTITLES, SOUND, QUALITY }

/** What a menu over the video is for. */
internal enum class Menu { TRACKS, CHAPTERS, DEVICES }

@Stable
internal class MenuState {
    /** Also after it is closed, while it fades. */
    var menu by mutableStateOf(Menu.TRACKS)
        private set
    var open by mutableStateOf(false)
        private set

    var tab by mutableStateOf(Tab.SUBTITLES)

    fun show(menu: Menu) {
        this.menu = menu
        open = true
    }

    fun close() {
        open = false
    }
}

private val MenuShape = RoundedCornerShape(16.dp)

/**
 * A card above the time bar, near the button that opens it, as in the desktop's player. [first] is the line that starts
 * with the focus.
 */
@Composable
internal fun BoxScope.PlayerMenu(model: PlayerModel, core: AppCore, state: MenuState, first: Modifier) {
    val isTv = sizes.isTv
    // A line pressed while the card fades out does nothing any more.
    fun choose(act: () -> Unit) {
        if (!state.open) return
        state.close()
        act()
    }
    if (state.open && !isTv) {
        // A tap beside the card closes it, and does nothing else.
        Box(
            Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { state.close() } }.semantics {
                contentDescription = tr("Close the menu")
                onClick { state.close(); true }
            },
        )
    }
    // On a phone the button for sound and subtitles is on the right. A TV has all its buttons on the left.
    val left = isTv || state.menu == Menu.CHAPTERS
    AnimatedVisibility(
        state.open,
        Modifier.align(if (left) Alignment.BottomStart else Alignment.BottomEnd).windowInsetsPadding(WindowInsets.displayCutout)
            .padding(sizes.sideMargin, if (isTv) 28.dp else 12.dp).padding(bottom = if (isTv) 84.dp else 90.dp),
        fadeIn() + scaleIn(initialScale = 0.96f, transformOrigin = TransformOrigin(if (left) 0f else 1f, 1f)), fadeOut(),
    ) {
        Column(
            Modifier
                .widthIn(max = if (isTv) 380.dp else 320.dp).fillMaxWidth().heightIn(max = 420.dp)
                .clip(MenuShape).background(Color(0xF2131317)).border(1.dp, colors.borderStrong, MenuShape)
                // Between its lines a tap isn't beside the card.
                .pointerInput(Unit) { detectTapGestures {} }
                .semantics {
                    paneTitle = when (state.menu) {
                        Menu.TRACKS -> tr("Sound and subtitles")
                        Menu.CHAPTERS -> tr("Chapters")
                        Menu.DEVICES -> tr("Play on")
                    }
                }
                // The arrows stay inside. Closing it gives the focus back while it is still fading out, and then they stay outside.
                .focusProperties {
                    onExit = { if (state.open) cancelFocusChange() }
                    onEnter = { if (!state.open) cancelFocusChange() }
                }.focusGroup()
                .padding(8.dp),
            Arrangement.spacedBy(6.dp),
        ) {
            when (state.menu) {
                Menu.TRACKS -> Tracks(model, state, first, ::choose)
                Menu.CHAPTERS -> Chapters(model, first, ::choose)
                Menu.DEVICES -> OtherDevices(model, core, first, ::choose)
            }
        }
    }
}

@Composable
private fun Title(text: String) = Label(text, Modifier.padding(start = 10.dp, top = 8.dp, bottom = 2.dp), fonts.label)

/** The lines of a menu. It opens at the line [start], with the one before it in view. Where there are more, they fade out. */
@Composable
private fun Lines(start: Int, lines: LazyListScope.() -> Unit) {
    val state = rememberLazyListState((start - 1).coerceAtLeast(0))
    if (!sizes.isTv) {
        LaunchedEffect(state) {
            // On a small screen there may be no room for both.
            val shown = snapshotFlow { state.layoutInfo }.first { it.visibleItemsInfo.isNotEmpty() }
            val line = shown.visibleItemsInfo.find { it.index == start }
            if (line == null || line.offset + line.size > shown.viewportEndOffset) state.scrollToItem(start)
        }
        return FadingLines(state, lines)
    }
    // The line with the focus stays clear of where they fade.
    CompositionLocalProvider(LocalBringIntoViewSpec provides remember { Pinned { it * 0.4f } }) { FadingLines(state, lines) }
}

@Composable
private fun FadingLines(state: LazyListState, lines: LazyListScope.() -> Unit) =
    LazyColumn(
        Modifier.graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
            drawContent()
            val fade = (28.dp.toPx() / size.height).coerceAtMost(0.5f)
            val above = if (state.canScrollBackward) Color.Transparent else Color.Black
            val below = if (state.canScrollForward) Color.Transparent else Color.Black
            drawRect(Brush.verticalGradient(0f to above, fade to Color.Black, 1 - fade to Color.Black, 1f to below), blendMode = BlendMode.DstIn)
        },
        state, verticalArrangement = Arrangement.spacedBy(2.dp), content = lines,
    )

@Composable
private fun Chapters(model: PlayerModel, first: Modifier, choose: (() -> Unit) -> Unit) {
    val chapters = model.chapters
    val now by remember(chapters) { derivedStateOf { chapters.indexOf(model.chapterAt(model.position)) } }
    // It opens at the chapter that is playing, which then stays the one with the focus.
    val start = remember { now.coerceAtLeast(0) }
    Title(tr("Chapters"))
    Lines(start) {
        itemsIndexed(chapters) { i, it ->
            Line(it.name, i == now, if (i == start) first else Modifier, time = clock((it.startSecs * 1000).toLong())) {
                choose { model.goTo(it.startSecs) }
            }
        }
    }
}

/** Where to go on with the video. */
@Composable
private fun OtherDevices(model: PlayerModel, core: AppCore, first: Modifier, choose: (() -> Unit) -> Unit) {
    val playing = model.playing ?: return
    val devices = devicesFor(core, playing.item)
    val here = thisDevice()
    Title(tr("Play on"))
    Lines(0) {
        item { Line(here, chosen = true, first) { choose {} } }
        items(devices.inOrder(), { it.id }) {
            Line(it.name, chosen = false, detail = it.remark().orEmpty(), enabled = it.refusal == null) { choose { model.handOver(it) } }
        }
    }
}

@Composable
private fun Tracks(model: PlayerModel, state: MenuState, first: Modifier, choose: (() -> Unit) -> Unit) {
    val playing = model.playing ?: return
    val stream = model.stream ?: return
    val tabs = Tab.entries.filter {
        when (it) {
            Tab.SUBTITLES -> true
            Tab.SOUND -> playing.audio.isNotEmpty()
            Tab.QUALITY -> playing.qualities.size > 1
        }
    }
    val tab = state.tab.takeIf { it in tabs } ?: Tab.SUBTITLES
    if (tabs.size == 1) {
        Title(tr("Subtitles"))
    } else {
        val chosen = remember { FocusRequester() }
        fun at(it: Boolean) = if (it) Modifier.focusRequester(chosen) else Modifier
        // From the list one comes to the chosen tab, not to the nearest.
        Row(Modifier.focusProperties { onEnter = { chosen.take() } }.focusGroup()) {
            tabs.forEach {
                val name = when (it) {
                    Tab.SUBTITLES -> tr("Subtitles")
                    Tab.SOUND -> tr("Sound")
                    Tab.QUALITY -> tr("Quality")
                }
                Chip(name, it == tab, { if (state.open) state.tab = it }, at(it == tab))
            }
        }
    }
    // Each of the lists starts at what is chosen in it.
    key(tab) {
        when (tab) {
            Tab.SOUND -> {
                val at = playing.audio.indexOfFirst { it.index == stream.audio }.coerceAtLeast(0)
                Lines(at) {
                    itemsIndexed(playing.audio) { i, it ->
                        Line(it.name, it.index == stream.audio, if (i == at) first else Modifier, it.detail) { choose { model.pickSound(it.index) } }
                    }
                }
            }
            Tab.SUBTITLES -> {
                // The first line is "Off".
                val at = playing.subtitles.indexOfFirst { it.index == stream.subtitle } + 1
                Lines(at) {
                    item { Line(tr("Off"), stream.subtitle == null, if (at == 0) first else Modifier) { choose { model.pickSubtitle(null) } } }
                    itemsIndexed(playing.subtitles) { i, it ->
                        Line(it.name, it.index == stream.subtitle, if (i + 1 == at) first else Modifier, it.detail) { choose { model.pickSubtitle(it.index) } }
                    }
                    if (BuildConfig.TEST_SERVERS.isNotEmpty() && stream.subtitle != null) {
                        item { Line("For testing: have the server draw them", stream.drawn) { choose { model.pickSubtitle(stream.subtitle, !stream.drawn) } } }
                    }
                }
            }
            Tab.QUALITY -> {
                val at = playing.qualities.indexOfFirst { it.limit == stream.limit }.coerceAtLeast(0)
                Lines(at) {
                    itemsIndexed(playing.qualities) { i, it ->
                        val usable = it.limit == null || !playing.onlyOriginal
                        Line(it.name, i == at, if (i == at) first else Modifier, enabled = usable) { choose { if (i != at) model.pickQuality(it.limit) } }
                    }
                    if (playing.onlyOriginal) item {
                        val why = tr("This server doesn't let your account convert video")
                        Label(why, Modifier.padding(horizontal = 12.dp, vertical = 6.dp), fonts.small, colors.textMuted, lines = 3)
                    }
                }
            }
        }
    }
}

/** One of several. The [chosen] one stands out as in the desktop's menus. */
@Composable
private fun Line(
    name: String,
    chosen: Boolean,
    modifier: Modifier = Modifier,
    detail: String = "",
    time: String = "",
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val look = if (chosen) Modifier.background(Color(0x1EFFFFFF), CardShape).border(1.dp, Color(0x44FFFFFF), CardShape) else Modifier
    Row(
        modifier.semantics { selected = chosen }.pressable(CardShape, onClick, enabled = enabled, grow = 1f).then(look).fillMaxWidth().heightIn(min = 44.dp)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Label(name, style = fonts.label, color = if (chosen) colors.text else if (enabled) colors.textSecondary else colors.textMuted, lines = 2)
            if (detail.isNotEmpty()) Label(detail, style = fonts.small, color = colors.textMuted, lines = 2)
        }
        if (time.isNotEmpty()) Label(time, style = fonts.small, color = if (chosen) colors.text else colors.textMuted)
        else if (chosen) Glyph(R.drawable.ic_check, colors.text, 16.dp)
    }
}
