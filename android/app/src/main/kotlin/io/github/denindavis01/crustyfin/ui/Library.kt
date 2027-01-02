package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.MediaLibrary
import io.github.denindavis01.crustyfin.core.LibraryQuery
import io.github.denindavis01.crustyfin.core.SortBy
import io.github.denindavis01.crustyfin.core.WatchFilter
import io.github.denindavis01.crustyfin.tr
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private const val PART = 60

/** What a library screen knows about its list besides the titles. */
data class Listing(val name: String, val total: Int, val genres: List<String>, val version: ULong, val loading: Boolean)

/**
 * A library's titles. The core keeps and sorts the list; the screen only asks for the parts that are
 * scrolled to, as a library can have thousands.
 */
class LibraryModel(private val core: AppCore, libraryId: String?) : ViewModel() {
    var query by mutableStateOf(LibraryQuery(libraryId.orEmpty(), SortBy.TITLE, WatchFilter.ALL, null))
        private set
    var listing by mutableStateOf<Listing?>(null)
        private set

    /** By place in the list. Those not loaded yet are missing. */
    val cards = mutableStateMapOf<Int, Card>()
    private val asked = mutableSetOf<Int>()
    private var following: Job? = null

    init {
        follow()
    }

    fun change(next: LibraryQuery) {
        if (next == query) return
        query = next
        listing = null
        cards.clear()
        follow()
    }

    /** The title at [index] came on screen. */
    fun show(index: Int) {
        val part = index / PART
        val at = listing ?: return
        if (!asked.add(part)) return
        viewModelScope.launch { core.events.attempt { load(part, at.version) } }
    }

    private fun follow() {
        following?.cancel()
        following = viewModelScope.launch {
            core.events.keepLoaded({ it != CoreEvent.ServersChanged && it != CoreEvent.SessionExpired }) {
                core.events.attempt { start() }
            }
        }
    }

    private suspend fun start() {
        if (query.libraryId.isEmpty()) {
            val first = core.ask { libraries() }.firstOrNull() ?: return
            query = query.copy(libraryId = first.id)
        }
        val wanted = query
        first(wanted)
        // A library that isn't loaded with the others is asked for by itself.
        if (listing?.loading == true) {
            core.ask { loadLibrary(wanted.libraryId) }
            first(wanted)
        }
    }

    private suspend fun first(wanted: LibraryQuery) {
        val part = core.ask { library(wanted, 0u, PART.toUInt()) }
        if (part == null) return
        val total = part.total.toInt()
        // Titles already shown stay until their part is loaded again.
        asked.clear()
        asked += 0
        cards.keys.filter { it >= total }.forEach(cards::remove)
        part.cards.forEachIndexed { i, card -> cards[i] = card }
        listing = Listing(part.name, total, part.genres, part.version, part.loading)
    }

    private suspend fun load(part: Int, version: ULong) {
        val wanted = query
        val start = part * PART
        val loaded = core.ask { library(wanted, start.toUInt(), PART.toUInt()) } ?: return
        if (wanted != query || version != listing?.version) return
        // A changed list is announced too, and then loaded from its start.
        if (loaded.version == version) loaded.cards.forEachIndexed { i, card -> cards[start + i] = card }
    }
}

val SortBy.label
    get() = when (this) {
        SortBy.TITLE -> tr("Title (A–Z)")
        SortBy.TITLE_DESCENDING -> tr("Title (Z–A)")
        SortBy.RECENTLY_ADDED -> tr("Recently added")
        SortBy.SCORE -> tr("Highest rated")
        SortBy.NEWEST -> tr("Newest")
        SortBy.OLDEST -> tr("Oldest")
        SortBy.LONGEST -> tr("Longest")
    }

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LibraryScreen(model: LibraryModel, libraries: List<MediaLibrary>) {
    val navigator = LocalNavigator.current
    val query = model.query
    val listing = model.listing
    val focus = rememberFocusKeeper(listing)
    val state = rememberLazyGridState()
    if (listing != null) {
        // Places keep the focus when their title changes, so only the last ones can lose it.
        val end = remember { arrayOf<Pair<Int, String?>>(0 to null) }
        val now = listing.total to model.cards[listing.total - 1]?.id
        SideEffect {
            val (total, last) = end[0]
            end[0] = now
            if (focus.holds && focus.last == last && now.first < total) focus.moveTo(now.second)
        }
    }
    var focused by remember { mutableStateOf<Card?>(null) }
    // The first place is the header's.
    MakesReady({ focused }) { state.layoutInfo.visibleItemsInfo.mapNotNull { model.cards[it.index - 1] } }
    val body: @Composable () -> Unit = {
        LazyVerticalGrid(
            GridCells.Adaptive(sizes.gridPoster),
            Modifier.fillMaxSize(), state,
            PaddingValues(start = sizes.sideMargin, end = sizes.sideMargin, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
            horizontalArrangement = Arrangement.spacedBy(sizes.gap),
            cacheWindow = Ahead,
        ) {
            item("header", { GridItemSpan(maxLineSpan) }) { LibraryHeader(model, libraries) }
            if (listing != null) {
                items(listing.total) { index ->
                    LaunchedEffect(index / PART, listing.version) { model.show(index) }
                    val card = model.cards[index]
                    // With the remote, the first title starts with the focus.
                    val at = if (card == null) {
                        Modifier
                    } else {
                        Modifier.keepsFocus(focus, card.id, index == 0).onFocusChanged { if (it.isFocused) focused = card }
                    }
                    PosterCard(card, null, at, navigator::open) { navigator.openMenu(it) }
                }
            }
        }
    }
    if (sizes.isTv) {
        CompositionLocalProvider(LocalBringIntoViewSpec provides remember { Pinned { it * 0.24f } }, body)
    } else {
        Box(Modifier.fillMaxSize()) {
            body()
            StatusBarShade()
        }
    }
    when {
        listing == null || (listing.total == 0 && listing.loading) -> Loading()
        listing.total == 0 -> Notice(
            if (query.filter == WatchFilter.FAVORITES) tr("No favorites here") else tr("Nothing to show"),
            tr("No title in this library matches."),
            Modifier.padding(top = 120.dp),
        )
    }
}

@Composable
private fun LibraryHeader(model: LibraryModel, libraries: List<MediaLibrary>) {
    val query = model.query
    val listing = model.listing
    var sorting by remember { mutableStateOf(false) }
    Column(Modifier.statusBarsPadding().padding(top = sizes.topMargin), Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Bottom) {
            Label(listing?.name ?: libraries.find { it.id == query.libraryId }?.name.orEmpty(), style = fonts.title)
            listing?.let { Label(titleCount(it.total), Modifier.padding(bottom = 3.dp), fonts.small, colors.textMuted) }
        }
        // A TV lists the libraries in its side menu.
        if (!sizes.isTv && libraries.size > 1) {
            ChipRow {
                items(libraries, { it.id }) {
                    Chip(it.name, it.id == query.libraryId, { model.change(LibraryQuery(it.id, query.sort, WatchFilter.ALL, null)) }, icon = it.kind.icon())
                }
            }
        }
        ChipRow {
            item { Chip(query.sort.label, false, { sorting = true }, icon = R.drawable.ic_arrow_up_down) }
            items(WatchFilter.entries) {
                val name = when (it) {
                    WatchFilter.ALL -> tr("All")
                    WatchFilter.UNWATCHED -> tr("Unwatched")
                    WatchFilter.FAVORITES -> tr("Favorites")
                }
                Chip(name, query.filter == it, { model.change(query.copy(filter = it)) })
            }
        }
        val genres = listing?.genres.orEmpty()
        if (genres.isNotEmpty()) {
            ChipRow {
                item { Chip(tr("All genres"), query.genre == null, { model.change(query.copy(genre = null)) }) }
                items(genres) { Chip(it, query.genre == it, { model.change(query.copy(genre = it)) }) }
            }
        }
    }
    if (sorting) {
        MenuDialog(tr("Sort by"), { sorting = false }) { first ->
            SortBy.entries.forEach {
                MenuLine(it.label, if (it == query.sort) first else Modifier, if (it == query.sort) R.drawable.ic_check else null) {
                    sorting = false
                    model.change(query.copy(sort = it))
                }
            }
        }
    }
}
