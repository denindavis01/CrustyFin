package io.github.denindavis01.crustyfin.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import coil3.compose.AsyncImage
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.atWidth
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.core.MediaLibrary
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

val CardShape = RoundedCornerShape(12.dp)

/** Lists make ready one screenful more than they show, so its pictures are there when it is scrolled to. */
@OptIn(ExperimentalFoundationApi::class)
val Ahead = LazyLayoutCacheWindow(aheadFraction = 1f, behindFraction = 0.5f)

/**
 * Loads the pages of titles that are likely to be opened next, once they have been there for a moment. With a remote that is
 * the one with the focus. With a finger it can be any on screen, so only shows, whose pages take the longest.
 */
@Composable
fun MakesReady(focused: () -> Card?, onScreen: () -> List<Card>) {
    val isTv = sizes.isTv
    val navigator = LocalNavigator.current
    val likely by rememberUpdatedState { if (isTv) listOfNotNull(focused()) else onScreen().filter { it.kind == ItemKind.SHOW } }
    LaunchedEffect(navigator) {
        snapshotFlow { likely().map { it.key } }.collectLatest { keys ->
            delay(400)
            if (keys.isNotEmpty()) navigator.makeReady(keys)
        }
    }
}

@Composable
fun Label(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = fonts.body,
    color: Color = colors.text,
    lines: Int = 1,
    align: TextAlign? = null,
) = Text(text, modifier, color, style = style, maxLines = lines, overflow = TextOverflow.Ellipsis, textAlign = align)

/** The first [lines] of a longer text, and pressed, all of it. */
@Composable
fun LongText(text: String, lines: Int, modifier: Modifier = Modifier) {
    var all by remember { mutableStateOf(false) }
    // The frame that shows the focus stands a little outside, so that the text lines up with what is around it.
    val outside = Modifier.layout { measurable, constraints ->
        val side = 8.dp.roundToPx()
        val framed = measurable.measure(constraints.offset(horizontal = 2 * side))
        layout(framed.width - 2 * side, framed.height) { framed.place(-side, 0) }
    }
    Label(
        text, outside.then(modifier).pressable(CardShape, { all = !all }, grow = 1f).padding(horizontal = 8.dp, vertical = 4.dp),
        color = colors.textSecondary, lines = if (all) Int.MAX_VALUE else lines,
    )
}

@Composable
fun Glyph(@DrawableRes icon: Int, tint: Color, size: Dp = 18.dp, modifier: Modifier = Modifier) =
    Icon(painterResource(icon), contentDescription = null, modifier.size(size), tint)

/** The servers that can be reached. When that changes, pictures that failed are tried again. */
val LocalReachable = compositionLocalOf { emptySet<String>() }

/** A picture as wide as its place, with [fallback] when the first can't be loaded and then the icon [missing]. */
@Composable
fun Picture(
    url: String?,
    width: Dp,
    modifier: Modifier = Modifier,
    fallback: String? = null,
    scale: ContentScale = ContentScale.Crop,
    alignment: Alignment = Alignment.Center,
    background: Color = colors.placeholder,
    @DrawableRes missing: Int? = null,
) {
    val pixels = with(LocalDensity.current) { width.roundToPx() }
    var failed by remember(url, fallback, LocalReachable.current) { mutableIntStateOf(0) }
    val shown = listOfNotNull(url, fallback).distinct().getOrNull(failed)
    if (shown == null && missing != null) {
        Box(modifier.background(background), Alignment.Center) { Glyph(missing, colors.textFaint, 32.dp) }
        return
    }
    AsyncImage(
        model = shown?.atWidth(pixels),
        contentDescription = null,
        modifier = modifier.background(background),
        contentScale = scale,
        alignment = alignment,
        onError = { if (shown != null) failed++ },
    )
}

/** Keeps the clock, and what [bar] adds below it, readable over a list that scrolls beneath it. */
@Composable
fun BoxScope.StatusBarShade(shown: Boolean = true, bar: @Composable () -> Unit = {}) =
    AnimatedVisibility(shown, Modifier.align(Alignment.TopCenter), fadeIn(), fadeOut()) {
        Column(Modifier.fillMaxWidth().background(colors.canvas.copy(alpha = 0.96f))) {
            Spacer(Modifier.windowInsetsTopHeight(WindowInsets.statusBars))
            bar()
        }
    }

/** Whether a list that starts with a picture has been scrolled by [distance]. */
@Composable
fun LazyListState.isPast(distance: Dp): Boolean {
    val pixels = with(LocalDensity.current) { distance.roundToPx() }
    val past by remember(this, pixels) {
        derivedStateOf { firstVisibleItemIndex > 0 || firstVisibleItemScrollOffset > pixels }
    }
    return past
}

/** A row of [Chip]s inside a list with side margins, which it may scroll into. */
@Composable
fun ChipRow(chips: LazyListScope.() -> Unit) {
    val margin = sizes.sideMargin
    LazyRow(
        Modifier.layout { row, space ->
            val more = margin.roundToPx()
            val width = space.maxWidth + 2 * more
            val placed = row.measure(space.copy(minWidth = width, maxWidth = width))
            layout(space.maxWidth, placed.height) { placed.place(-more, 0) }
        },
        // Chips have a ring of 3 dp around them.
        contentPadding = PaddingValues(horizontal = margin - 3.dp),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        content = chips,
    )
}

/** How many titles a list has. */
fun titleCount(count: Int) = if (count == 1) tr("1 title") else trf("{} titles", count)

/** The main button of a screen is [filled]. */
@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    filled: Boolean = false,
    enabled: Boolean = true,
    @DrawableRes after: Int? = null,
) {
    val ink = (if (filled) colors.onAccent else colors.text).copy(alpha = if (enabled) 1f else 0.4f)
    Row(
        modifier
            .semantics { role = Role.Button }
            .pressable(CircleShape, onClick, enabled = enabled)
            .padding(3.dp)
            .background(if (filled) colors.accent else colors.pill, CircleShape)
            .border(1.dp, if (filled) Color.Transparent else colors.border, CircleShape)
            .height(sizes.button)
            .padding(horizontal = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        icon?.let { Glyph(it, ink, 16.dp) }
        Label(text, Modifier.weight(1f, fill = false), fonts.label, ink)
        after?.let { Glyph(it, ink, 14.dp) }
    }
}

@Composable
fun RoundButton(
    @DrawableRes icon: Int,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = colors.text,
) {
    Box(
        modifier
            .semantics {
                role = Role.Button
                contentDescription = description
            }
            .pressable(CircleShape, onClick)
            .padding(3.dp)
            .background(colors.pill, CircleShape)
            .border(1.dp, colors.border, CircleShape)
            .size(sizes.button),
        contentAlignment = Alignment.Center,
    ) { Glyph(icon, tint) }
}

/** One of several choices. */
@Composable
fun Chip(text: String, chosen: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier, @DrawableRes icon: Int? = null) {
    val ink = if (chosen) colors.onAccent else colors.textSecondary
    Row(
        modifier
            .semantics { selected = chosen }
            .pressable(CircleShape, onClick)
            .padding(3.dp)
            .background(if (chosen) colors.accent else colors.pill, CircleShape)
            .border(1.dp, if (chosen) Color.Transparent else colors.border, CircleShape)
            .defaultMinSize(minHeight = 34.dp)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        icon?.let { Glyph(it, ink, 14.dp) }
        Label(text, style = fonts.small, color = ink)
    }
}

/** A title with its poster. Without a card yet, an empty place for one. */
@Composable
fun PosterCard(card: Card?, width: Dp?, modifier: Modifier = Modifier, onOpen: (Card) -> Unit, onHold: (Card) -> Unit) =
    CardFrame(card, width, 2f / 3f, modifier, onOpen, onHold) { shown ->
        Picture(card?.poster, shown, Modifier.fillMaxSize(), fallback = card?.wide, missing = card?.kind?.icon())
    }

private fun ItemKind.icon() = if (this == ItemKind.SHOW || this == ItemKind.EPISODE) R.drawable.ic_tv else R.drawable.ic_film

/** A title with a 16:9 picture. */
@Composable
fun WideCard(card: Card, width: Dp?, modifier: Modifier = Modifier, onOpen: (Card) -> Unit, onHold: (Card) -> Unit) =
    CardFrame(card, width, 16f / 9f, modifier, onOpen, onHold) { shown ->
        Picture(card.wide, shown, Modifier.fillMaxSize(), fallback = card.wideFallback, missing = card.kind.icon())
    }

/** A library with its picture. */
@Composable
fun LibraryCard(library: MediaLibrary, width: Dp, modifier: Modifier = Modifier, onOpen: () -> Unit) {
    Column(Modifier.width(width)) {
        Box(
            modifier.semantics(mergeDescendants = true) { contentDescription = library.name }
                .pressable(CardShape, onOpen, grow = 1.06f)
                .fillMaxWidth().aspectRatio(16f / 9f).clip(CardShape).background(colors.placeholder),
        ) { Picture(library.image, width, Modifier.fillMaxSize(), missing = library.kind.icon()) }
        Spacer(Modifier.height(8.dp))
        Label(library.name, style = fonts.label)
    }
}

@Composable
private fun CardFrame(
    card: Card?,
    width: Dp?,
    ratio: Float,
    modifier: Modifier,
    onOpen: (Card) -> Unit,
    onHold: (Card) -> Unit,
    picture: @Composable (Dp) -> Unit,
) {
    Column(if (width == null) Modifier.fillMaxWidth() else Modifier.width(width)) {
        val navigator = LocalNavigator.current
        val press = if (card == null) {
            Modifier
        } else {
            Modifier
                .semantics(mergeDescendants = true) {
                    contentDescription = listOf(card.title, card.subtitle).filter(String::isNotEmpty).joinToString(", ")
                }
                .plays { navigator.play(card) }
                .pressable(CardShape, { onOpen(card) }, { onHold(card) }, grow = 1.06f)
        }
        BoxWithConstraints(modifier.then(press).fillMaxWidth().aspectRatio(ratio).clip(CardShape).background(colors.placeholder)) {
            picture(maxWidth)
            if (card != null) CardMarks(card)
        }
        Spacer(Modifier.height(8.dp))
        Label(card?.title.orEmpty(), style = fonts.label)
        Label(
            listOfNotNull(card?.subtitle?.ifEmpty { null }, card?.server).joinToString(" • "),
            style = fonts.small, color = colors.textMuted,
        )
    }
}

@Composable
private fun BoxScope.CardMarks(card: Card) {
    Row(Modifier.align(Alignment.TopEnd).padding(6.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (card.favorite) Mark(R.drawable.ic_heart_filled, Color(0xFFF43F5E))
        if (card.played) Mark(R.drawable.ic_check, Color(0xFF34D399))
    }
    val progress = card.progress ?: return
    Box(
        Modifier.align(Alignment.BottomCenter).fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Color(0xB3000000))))
            .padding(8.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
            card.minutesLeft?.let { Label(trf("{}m left", it), style = fonts.small, color = Color.White) }
            ProgressBar(progress)
        }
    }
}

@Composable
private fun Mark(@DrawableRes icon: Int, tint: Color) =
    Box(Modifier.size(22.dp).background(Color(0xA6000000), CircleShape), Alignment.Center) { Glyph(icon, tint, 12.dp) }

@Composable
fun ProgressBar(progress: Float, modifier: Modifier = Modifier) =
    Box(modifier.fillMaxWidth().height(4.dp).clip(CircleShape).background(Color(0x59FFFFFF))) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(progress).background(Color.White, CircleShape))
    }

@Composable
fun Loading(modifier: Modifier = Modifier) = Box(modifier.fillMaxSize(), Alignment.Center) {
    CircularProgressIndicator(Modifier.size(32.dp), colors.textSecondary, strokeWidth = 3.dp)
}

/** Says why a screen is empty, with something to do about it. */
@Composable
fun Notice(title: String, detail: String, modifier: Modifier = Modifier, action: @Composable () -> Unit = {}) = Column(
    modifier.fillMaxSize().padding(32.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally,
) {
    Label(title, style = fonts.section, lines = 2, align = TextAlign.Center)
    Label(detail, Modifier.widthIn(max = 420.dp), color = colors.textSecondary, lines = 6, align = TextAlign.Center)
    Spacer(Modifier.height(4.dp))
    action()
}
