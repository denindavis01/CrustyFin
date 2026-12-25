package io.github.denindavis01.crustyfin.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.ReportDrawn
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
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
import io.github.denindavis01.crustyfin.atWidth
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.Facts
import io.github.denindavis01.crustyfin.core.Home
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.core.Spotlight
import io.github.denindavis01.crustyfin.fetchAhead
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlin.math.absoluteValue
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

private const val SPOTLIGHT_MILLIS = 9_000L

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
    val navigator = LocalNavigator.current
    val focus = rememberFocusKeeper(home)
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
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
                        spotlight, focus,
                        // Shows all of the banner, not just its buttons.
                        Modifier.onFocusChanged { if (it.hasFocus) scope.launch { list.animateScrollToItem(0) } },
                    )
                }
            }
            itemsIndexed(home.rows, { _, row -> row.section.name }) { i, row ->
                val top = if (i == 0 && spotlight.isEmpty()) Modifier.statusBarsPadding().padding(top = sizes.topMargin) else Modifier
                CardStrip(
                    row.title, row.section.name, row.cards, focus, top,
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

/** A row of titles. It remembers how far it was scrolled, and Back first goes to its start. */
@OptIn(ExperimentalFoundationApi::class)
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
) {
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var focused by remember { mutableIntStateOf(-1) }
    focus.StaysIn(remember(cards) { cards.map { "$id/${it.id}" } })
    val margin = sizes.sideMargin
    val row: @Composable () -> Unit = {
        LazyRow(
            Modifier.fillMaxWidth().onFocusChanged { if (!it.hasFocus) focused = -1 }, list,
            contentPadding = PaddingValues(horizontal = margin, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(sizes.gap),
            cacheWindow = Ahead,
        ) {
            itemsIndexed(cards, { _, card -> card.id }) { i, card ->
                val at = Modifier.keepsFocus(focus, "$id/${card.id}", first && i == 0)
                    .onFocusChanged { if (it.isFocused) focused = i }
                if (wide) {
                    WideCard(card, sizes.wide, at, onOpen, onHold)
                } else {
                    PosterCard(card, sizes.poster, at, onOpen, onHold)
                }
            }
        }
    }
    Column(modifier) {
        Label(title, Modifier.padding(horizontal = margin).padding(bottom = 6.dp), fonts.section)
        if (sizes.isTv) {
            BackHandler(focused > 0) {
                scope.launch {
                    list.scrollToItem(0)
                    focus.moveTo("$id/${cards.first().id}")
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
private fun SpotlightBanner(titles: List<Spotlight>, focus: FocusKeeper, modifier: Modifier = Modifier) {
    val navigator = LocalNavigator.current
    var index by rememberSaveable { mutableIntStateOf(0) }
    var held by remember { mutableStateOf(false) }
    val at = index.mod(titles.size)
    LaunchedEffect(at, held, titles.size) {
        // It doesn't change under someone about to press a button.
        while (!held && titles.size > 1) {
            delay(SPOTLIGHT_MILLIS)
            index = at + 1
        }
    }
    val context = LocalContext.current
    val screen = LocalWindowInfo.current.containerSize
    val following = titles[(at + 1) % titles.size]
    val soon = if (titles.size < 2) emptyList() else listOfNotNull(
        (following.facts.backdrop ?: following.card.wide)?.atWidth(screen.width),
        // In light mode the title is in letters.
        following.facts.logo.takeUnless { colors.isLight },
    )
    LaunchedEffect(soon) {
        // By then the one on screen has been loaded.
        delay(SPOTLIGHT_MILLIS / 4)
        context.fetchAhead(*soon.toTypedArray())
    }
    val window = with(LocalDensity.current) { screen.height.toDp() }
    val portrait = LocalConfiguration.current.let { it.screenHeightDp > it.screenWidthDp }
    val height = if (portrait) window * 0.58f else maxOf(window * 0.72f, 260.dp)
    Box(
        modifier
            .fillMaxWidth()
            .height(height)
            .onFocusChanged { held = it.hasFocus }
            .pointerInput(titles.size) {
                var dragged = 0f
                detectHorizontalDragGestures(
                    onDragStart = { dragged = 0f },
                    onDragEnd = { if (dragged.absoluteValue > 48.dp.toPx()) index += if (dragged < 0) 1 else -1 },
                ) { _, by -> dragged += by }
            },
    ) {
        Crossfade(titles[at], Modifier.fillMaxSize(), label = "spotlight") { title ->
            Box(Modifier.fillMaxSize()) {
                Backdrop(title.facts.backdrop ?: title.card.wide, Modifier.fillMaxSize())
                Column(
                    Modifier.align(Alignment.BottomStart).padding(horizontal = sizes.sideMargin)
                        .padding(bottom = sizes.button + 28.dp).widthIn(max = 520.dp),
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
            Modifier.align(Alignment.BottomStart).padding(horizontal = sizes.buttonMargin, vertical = 10.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            PillButton(
                tr("Details"), dropUnlessResumed { navigator.open(card) }, Modifier.keepsFocus(focus, "spotlight", first = true),
                R.drawable.ic_info, filled = true,
            )
            if (sizes.isTv && titles.size > 1) {
                RoundButton(R.drawable.ic_chevron_right, tr("Next title"), { index = at + 1 }, Modifier.keepsFocus(focus, "spotlight-next"))
            }
        }
        Dots(titles.size, at, Modifier.align(Alignment.BottomEnd).padding(horizontal = sizes.sideMargin, vertical = 28.dp))
    }
}

@Composable
private fun Dots(count: Int, at: Int, modifier: Modifier) = Row(modifier, Arrangement.spacedBy(5.dp)) {
    if (count > 1) {
        repeat(count) {
            val here = it == at
            Box(Modifier.size(if (here) 16.dp else 5.dp, 5.dp).background(if (here) colors.text else colors.textFaint, CircleShape))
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

