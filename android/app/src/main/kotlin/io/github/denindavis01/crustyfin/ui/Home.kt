package io.github.denindavis01.crustyfin.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.ReportDrawn
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.withInfiniteAnimationFrameMillis
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.compose.dropUnlessResumed
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.CardRow
import io.github.denindavis01.crustyfin.core.Facts
import io.github.denindavis01.crustyfin.core.Home
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.core.Spotlight
import io.github.denindavis01.crustyfin.atWidth
import io.github.denindavis01.crustyfin.fetchAhead
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** As long as on the desktop. */
private const val SPOTLIGHT_MILLIS = 6_500L

/** The banner has no end: it begins in the middle of so many rounds. */
private const val ROUNDS = 1_000

class HomeModel(private val core: AppCore) : ViewModel() {
    private val now = MutableStateFlow<Home?>(null)
    val home = now.asStateFlow()

    init {
        viewModelScope.launch {
            core.events.keepLoaded({ true }) { core.events.attempt { now.value = core.ask { home() } } }
        }
    }

    fun refresh() = core.act { refresh() }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HomeScreen(model: HomeModel, accounts: Accounts) {
    val home = model.home.collectAsStateWithLifecycle().value ?: return
    val spotlight = home.spotlight
    if (spotlight.isEmpty() && home.rows.isEmpty()) {
        when {
            home.loading -> Loading()
            accounts.servers.any { it.isPrimary && it.health == ServerHealth.OFFLINE } -> Notice(
                trf("Can't reach {}", accounts.servers.first { it.isPrimary }.label),
                tr("CrustyFin keeps trying. Check that the server is on and that this device is on the right network."),
            ) { PillButton(tr("Try again"), { model.refresh() }, icon = R.drawable.ic_refresh_cw) }
            else -> Notice(tr("Nothing here yet"), tr("Titles show up here once your libraries have some.")) {
                PillButton(tr("Look again"), { model.refresh() }, icon = R.drawable.ic_refresh_cw)
            }
        }
        return
    }
    // Tells the system, and whoever measures it, that the app has started.
    ReportDrawn()
    val context = LocalContext.current
    val wide = LocalWindowInfo.current.containerSize.width
    LaunchedEffect(home.nextLaunch, wide) {
        home.nextLaunch?.let { context.fetchAhead((it.facts.backdrop ?: it.card.wide)?.atWidth(wide), it.facts.logo) }
    }
    val navigator = LocalNavigator.current
    val focus = rememberFocusKeeper(home)
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val atTop by remember { derivedStateOf { list.firstVisibleItemIndex == 0 } }
    val rows: @Composable () -> Unit = {
        LazyColumn(
            Modifier.fillMaxSize(), list,
            contentPadding = PaddingValues(bottom = if (sizes.isTv) 48.dp else 24.dp),
            verticalArrangement = Arrangement.spacedBy(sizes.rowGap),
            cacheWindow = Ahead,
        ) {
            if (spotlight.isNotEmpty()) {
                item("spotlight") {
                    SpotlightBanner(
                        spotlight, focus, atTop,
                        // Shows all of the banner, not just its buttons.
                        Modifier.onFocusChanged { if (it.hasFocus) scope.launch { list.animateScrollToItem(0) } },
                    )
                }
            }
            itemsIndexed(home.rows, { _, row -> row.id }) { i, row ->
                val top = if (i == 0 && spotlight.isEmpty()) Modifier.statusBarsPadding().padding(top = sizes.topMargin) else Modifier
                if (row.section == HomeSection.LIBRARIES) {
                    Strip(row.title, row.id, row.libraries, { it.id }, focus, top, first = i == 0 && spotlight.isEmpty()) { library, at ->
                        LibraryCard(library, sizes.wide, at) { navigator.library(library.id) }
                    }
                } else CardStrip(
                    row.title, row.id, row.cards, focus, top,
                    wide = row.section == HomeSection.CONTINUE_WATCHING || row.section == HomeSection.NEXT_UP,
                    first = i == 0 && spotlight.isEmpty(),
                    onHold = { navigator.openMenu(it, row.section) },
                )
            }
        }
    }
    if (sizes.isTv) {
        val pinned = remember { Pinned { it * 0.28f } }
        CompositionLocalProvider(LocalBringIntoViewSpec provides pinned, rows)
    } else {
        Box(Modifier.fillMaxSize()) {
            rows()
            StatusBarShade(spotlight.isEmpty() || list.isPast(220.dp))
        }
    }
}

/** Each library has its own row in one section. */
private val CardRow.id get() = section.name + libraryId.orEmpty()

/** A row of titles. */
@Composable
fun CardStrip(
    title: String,
    id: String,
    cards: List<Card>,
    focus: FocusKeeper,
    modifier: Modifier = Modifier,
    wide: Boolean = false,
    first: Boolean = false,
    onHold: (Card) -> Unit = LocalNavigator.current::openMenu,
    onOpen: (Card) -> Unit = LocalNavigator.current::open,
) = Strip(title, id, cards, { it.id }, focus, modifier, first, { focused, onScreen -> MakesReady(focused, onScreen) }) { card, at ->
    if (wide) {
        WideCard(card, sizes.wide, at, onOpen, onHold)
    } else {
        PosterCard(card, sizes.poster, at, onOpen, onHold)
    }
}

/** A row of [things]. It remembers how far it was scrolled, and Back first goes to its start. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun <T> Strip(
    title: String,
    id: String,
    things: List<T>,
    idOf: (T) -> String,
    focus: FocusKeeper,
    modifier: Modifier = Modifier,
    first: Boolean = false,
    ahead: @Composable (focused: () -> T?, onScreen: () -> List<T>) -> Unit = { _, _ -> },
    card: @Composable (T, Modifier) -> Unit,
) {
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var focused by remember { mutableIntStateOf(-1) }
    focus.StaysIn(remember(things) { things.map { "$id/${idOf(it)}" } })
    ahead({ things.getOrNull(focused) }) { list.layoutInfo.visibleItemsInfo.mapNotNull { things.getOrNull(it.index) } }
    val margin = sizes.sideMargin
    val row: @Composable () -> Unit = {
        LazyRow(
            Modifier.fillMaxWidth().onFocusChanged { if (!it.hasFocus) focused = -1 }, list,
            contentPadding = PaddingValues(horizontal = margin, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(sizes.gap),
            cacheWindow = Ahead,
        ) {
            itemsIndexed(things, { _, thing -> idOf(thing) }) { i, thing ->
                val at = Modifier.keepsFocus(focus, "$id/${idOf(thing)}", first && i == 0)
                    .onFocusChanged { if (it.isFocused) focused = i }
                card(thing, at)
            }
        }
    }
    Column(modifier) {
        Label(title, Modifier.padding(horizontal = margin).padding(bottom = 6.dp), fonts.section)
        if (sizes.isTv) {
            BackHandler(focused > 0) {
                scope.launch {
                    list.scrollToItem(0)
                    focus.moveTo("$id/${idOf(things.first())}")
                }
            }
            val start = with(LocalDensity.current) { margin.toPx() }
            CompositionLocalProvider(LocalBringIntoViewSpec provides remember(start) { Pinned { start } }, row)
        } else {
            row()
        }
    }
}

@Composable
private fun SpotlightBanner(titles: List<Spotlight>, focus: FocusKeeper, inSight: Boolean, modifier: Modifier = Modifier) {
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    val count = titles.size
    val pager = key(count) { rememberPagerState(count * (ROUNDS / 2)) { if (count > 1) count * ROUNDS else 1 } }
    val at = pager.currentPage.mod(count)
    var focused by remember { mutableStateOf(false) }
    val dragged by pager.interactionSource.collectIsDraggedAsState()
    // It doesn't change under someone about to press a button, nor where nobody sees it.
    val held = focused || dragged || !inSight || count < 2
    var passed by remember { mutableFloatStateOf(1f) }
    // Longer for those who asked Android for more time.
    val stays = LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(SPOTLIGHT_MILLIS, containsText = true) ?: SPOTLIGHT_MILLIS
    suspend fun next() = pager.animateScrollToPage(pager.currentPage + 1, animationSpec = tween(650, easing = FastOutSlowInEasing))
    LaunchedEffect(pager, pager.settledPage, held, stays) {
        passed = if (held) 1f else 0f
        if (held) return@LaunchedEffect
        launch {
            val start = withInfiniteAnimationFrameMillis { it }
            while (passed < 1f) {
                // As often as the line grows by about a pixel.
                delay(80)
                withInfiniteAnimationFrameMillis { passed = ((it - start).toFloat() / stays).coerceAtMost(1f) }
            }
        }
        delay(stays)
        next()
    }
    val window = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
    val portrait = LocalConfiguration.current.let { it.screenHeightDp > it.screenWidthDp }
    val whole = if (portrait) window * 0.58f else maxOf(window * 0.72f, 260.dp)
    Box(
        modifier
            .fillMaxWidth()
            // Always with room for the text and the buttons.
            .height(maxOf(whole * sizes.spotlight, 260.dp))
            .onFocusChanged { focused = it.hasFocus },
    ) {
        // One more on each side, so that its picture is there when it comes.
        HorizontalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = if (count > 1) 1 else 0, userScrollEnabled = !sizes.isTv) { page ->
            val title = titles[page.mod(count)]
            fun PagerState.away() = currentPage - page + currentPageOffsetFraction
            Box(Modifier.fillMaxSize()) {
                Backdrop(
                    title.facts.backdrop ?: title.card.wide,
                    // The pictures stay in place and the next one fades in over the last. Only the texts move.
                    Modifier.fillMaxSize().graphicsLayer {
                        val away = pager.away()
                        translationX = away * size.width
                        alpha = if (away >= 1) 0f else (1 + away).coerceIn(0f, 1f)
                    },
                )
                Column(
                    Modifier.align(Alignment.BottomStart).padding(horizontal = sizes.sideMargin)
                        .padding(bottom = sizes.button + 28.dp).widthIn(max = 520.dp)
                        .graphicsLayer { alpha = (1 - 1.5f * abs(pager.away())).coerceAtLeast(0f) },
                    Arrangement.spacedBy(8.dp),
                ) {
                    TitleArt(title.facts, title.card.title)
                    FactsLine(title.facts)
                    Label(title.facts.overview, color = colors.textSecondary, lines = 2)
                }
            }
        }
        // Outside the fade, so the buttons keep the focus while the title changes.
        val card = titles[at].card
        Row(
            Modifier.align(Alignment.BottomStart).plays { navigator.play(card) }.padding(horizontal = sizes.buttonMargin, vertical = 10.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            PillButton(
                tr("Details"), dropUnlessResumed { navigator.open(card) }, Modifier.keepsFocus(focus, "spotlight", first = true),
                R.drawable.ic_info, filled = true,
            )
            if (sizes.isTv && titles.size > 1) {
                RoundButton(R.drawable.ic_chevron_right, tr("Next title"), { scope.launch { next() } }, Modifier.keepsFocus(focus, "spotlight-next"))
            }
        }
        // Halfway to the next title the line is that one's, which has only begun.
        val filled = { if (held || pager.currentPage == pager.settledPage) passed else 0f }
        Dots(count, at, filled, Modifier.align(Alignment.BottomEnd).padding(horizontal = sizes.sideMargin, vertical = 28.dp))
    }
}

/** The one for the title on screen is a line, which fills until the next title comes. */
@Composable
private fun Dots(count: Int, at: Int, passed: () -> Float, modifier: Modifier) = Row(modifier, Arrangement.spacedBy(5.dp)) {
    if (count > 1) {
        repeat(count) {
            val width by animateDpAsState(if (it == at) 28.dp else 5.dp, tween(260), label = "dot")
            val ink = colors.text
            Box(
                Modifier.size(width, 5.dp).clip(CircleShape).background(colors.textFaint).drawBehind {
                    if (it == at) drawRoundRect(ink, size = size.copy(width = size.width * passed()), cornerRadius = CornerRadius(size.height / 2))
                },
            )
        }
    }
}

/** A wide picture that fades into the page below it, and to the left where text stands on it. */
@Composable
fun Backdrop(url: String?, modifier: Modifier = Modifier) {
    val window = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() }
    val canvas = colors.canvas
    Box(modifier) {
        Picture(url, window, Modifier.fillMaxSize(), alignment = Alignment.TopCenter, background = canvas)
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(0f to canvas.copy(alpha = 0.25f), 0.35f to canvas.copy(alpha = 0.1f), 1f to canvas)
            )
        )
        if (sizes.isTv) {
            Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(0f to canvas.copy(alpha = 0.85f), 0.6f to Color.Transparent)))
        }
    }
}

/** The title as its own artwork, or in letters when there is none. */
@Composable
fun TitleArt(facts: Facts, title: String, modifier: Modifier = Modifier) {
    val logo = facts.logo
    if (logo == null || colors.isLight) {
        Label(title, modifier, fonts.display, lines = 3)
        return
    }
    var missing by remember(logo) { mutableStateOf(false) }
    if (missing) {
        Label(title, modifier, fonts.display, lines = 3)
    } else {
        coil3.compose.AsyncImage(
            logo, title, modifier.width(260.dp).height(92.dp),
            contentScale = ContentScale.Fit, alignment = Alignment.BottomStart, onError = { missing = true },
        )
    }
}

@Composable
fun FactsLine(facts: Facts, modifier: Modifier = Modifier, extra: String? = null) = Row(
    modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
) {
    facts.score?.let {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            Glyph(R.drawable.ic_star_filled, Color(0xFFFBBF24), 13.dp)
            Label("%.1f".format(it), style = fonts.label)
        }
    }
    val words = listOfNotNull(
        extra, facts.year?.toString(), facts.minutes?.let(::duration), facts.officialRating, facts.quality,
    )
    Label(words.joinToString("  •  "), style = fonts.small, color = colors.textSecondary)
}

fun duration(minutes: Long): String = 
    if (minutes < 60) trf("{}m", minutes) else trf("{}h {}m", minutes / 60, minutes % 60)

