package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.compose.dropUnlessResumed
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.Shown
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.Details
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.Episode
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.core.Person
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.Upcoming
import io.github.denindavis01.crustyfin.core.VersionKey
import io.github.denindavis01.crustyfin.forPeople
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Calendar

private const val SEASON = "season"

/** The most names in one line of the credits, and in the cast. */
private const val MOST_CREDITED = 8
private const val MOST_CAST = 40

class DetailsModel(val core: AppCore, private val key: ItemKey, private val saved: SavedStateHandle) : ViewModel() {
    var page by mutableStateOf<Details?>(null)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    /** The devices that are there, and whether they can play this title. */
    var where by mutableStateOf(emptyList<RemoteDevice>())
        private set

    /** The file picked by hand. Until then it's the one the core starts with. */
    var picked by mutableStateOf<VersionKey?>(null)
    private val stillThere get() = picked?.takeIf { pick -> page?.versions?.any { it.key == pick } == true }
    val version get() = stillThere ?: page?.version
    private var loading: Job? = null
    private var ahead: Job? = null

    /** Something of the page is on its way. */
    var busy by mutableStateOf(false)
        private set
    private var isWhole = false

    /** What loads asks every server at once. */
    private var merges = false

    /** How often the whole page came. */
    private var arrived = 0

    /** A library came while something of the page was loading. */
    private var libraryCame = false
    private var day = today()

    init {
        load()
        viewModelScope.launch {
            core.events.changes.collect { event ->
                when (event) {
                    // The seasons are there before the rest, and then the episodes.
                    is CoreEvent.PageArrived -> if (!isWhole && event.serverId == key.serverId && event.itemId == key.itemId) refresh()
                    // A mark made here or elsewhere shows on the page.
                    is CoreEvent.ItemChanged -> if (loading?.isActive != true) refresh()
                    is CoreEvent.LibraryChanged -> if (loading?.isActive == true) libraryCame = true else addCopies()
                    else -> {}
                }
            }
        }
    }

    fun load() = load(known = true)

    /** With [known], what is known already shows meanwhile. With [merged], every server is asked at once. */
    private fun load(known: Boolean, merged: Boolean = false) {
        problem = null
        loading?.cancel()
        busy = true
        isWhole = false
        merges = merged
        day = today()
        loading = viewModelScope.launch {
            if (known) refresh()
            try {
                val season = saved.get<String>(SEASON)
                var loaded = core.ask { details(key, season, merged) }
                page = loaded
                if (loaded.moreCopies) {
                    // Other servers' copies follow, so a slow server doesn't hold up the page.
                    // A season that only they have, or know to be coming, isn't on this page yet.
                    merges = true
                    loaded = core.ask { details(key, season ?: loaded.season, true) }
                    page = loaded
                }
                // The one that was chosen can be gone, or have another key once it has begun.
                if (season != null) loaded.season?.let { saved[SEASON] = it }
                isWhole = true
                arrived++
                loadOtherSeasons()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // Without a title the page is nothing but the problem.
                if (page?.card?.title.isNullOrEmpty()) problem = e.forPeople() else core.events.say(e.forPeople(), isError = true)
            }
            done()
        }
    }

    private fun done() {
        busy = false
        if (libraryCame) viewModelScope.launch { addCopies() }
    }

    /** A server whose library came after the page can have the title too, and with it what the page still waits for. */
    private suspend fun addCopies() {
        libraryCame = false
        core.events.attempt {
            val more = core.ask { knownDetails(key) }?.moreCopies == true
            // A season can have been chosen meanwhile.
            if (loading?.isActive == true) libraryCame = true else if (more) load(known = false, merged = true)
        }
    }

    /** What is still to come is told from the day it is. */
    fun lookAtDay(now: Int = today()) {
        if (now != day && page?.next != null) load()
    }

    /** So that they are there at once when they are chosen. */
    private fun loadOtherSeasons() {
        ahead?.cancel()
        if ((page?.seasons?.size ?: 0) > 1) ahead = viewModelScope.launch { core.ask { loadSeasonsAhead(key) } }
    }

    private suspend fun refresh() {
        val before = arrived
        core.events.attempt {
            val known = core.ask { knownDetails(key) } ?: return@attempt
            // The whole page came meanwhile, and this is from before it.
            if (arrived != before) return@attempt
            // While the page loads, a season that was just left can still arrive.
            val wanted = saved.get<String>(SEASON)
            when {
                known.season == null || wanted == null || known.season == wanted -> page = known
                // Another page of this show chose another season.
                isWhole -> load(known = false)
            }
        }
    }

    fun select(season: String) {
        val before = page ?: return
        if (before.season == season) return
        page = before.copy(season = season, episodes = emptyList(), upcoming = emptyList())
        if (!isWhole) {
            // The rest of the page isn't there yet. It is asked for again, with this season.
            saved[SEASON] = season
            return load(known = false, merged = merges)
        }
        loading?.cancel()
        busy = true
        loading = viewModelScope.launch {
            val worked = core.events.attempt {
                page = core.ask { selectSeason(key, season) }
                saved[SEASON] = season
            }
            if (worked) loadOtherSeasons() else page = before
            done()
        }
    }

    /** Chooses [season], and waits until its episodes are there. */
    suspend fun open(season: String) {
        select(season)
        loading?.join()
    }

    /** Chooses [season], and gives the episode to start it with: the first that hasn't been watched, or else the first. */
    suspend fun startOf(season: String): Card? {
        select(season)
        if (page?.episodes.isNullOrEmpty()) loading?.join()
        val episodes = page?.takeIf { it.season == season }?.episodes.orEmpty().map { it.card }
        return episodes.find { !it.played } ?: episodes.firstOrNull()
    }

    /** Only a file picked by hand is named, so the core can take another server's when this one is down. */
    fun order(fromStart: Boolean) = page?.let { PlayOrder(key, stillThere, it.generation, fromStart) }

    suspend fun askWhere() {
        where = core.devices.ask(key)
    }

    fun setWatched(watched: Boolean) = page?.card?.key?.let { core.act { setWatched(it, watched) } }
    fun setFavorite(favorite: Boolean) = page?.card?.key?.let { core.act { setFavorite(it, favorite) } }
}

private fun today() = Calendar.getInstance().let { it[Calendar.YEAR] * 1000 + it[Calendar.DAY_OF_YEAR] }

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun DetailsScreen(model: DetailsModel) {
    val navigator = LocalNavigator.current
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(model) {
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                model.lookAtDay()
                delay(60_000)
            }
        }
    }
    val page = model.page
    val problem = model.problem
    if (page == null || (problem != null && page.card.title.isEmpty())) {
        if (problem == null) Loading() else {
            Notice(tr("This title didn't load"), problem) { PillButton(tr("Try again"), model::load, icon = R.drawable.ic_refresh_cw, filled = true) }
        }
        return
    }
    val focus = rememberFocusKeeper(page)
    Box(Modifier.fillMaxSize()) {
        val art = page.facts.backdrop ?: page.card.wide
        // On a TV the picture stays behind the page; on a phone it scrolls away with the title.
        if (sizes.isTv) Backdrop(art, Modifier.fillMaxSize())
        val list = rememberLazyListState()
        val scope = rememberCoroutineScope()
        val barHeight = with(LocalDensity.current) { 110.dp.roundToPx() }
        val isTv = sizes.isTv
        fun openNext(season: String) {
            scope.launch {
                model.open(season)
                val now = model.page?.takeIf { it.season == season && it.upcoming.isNotEmpty() } ?: return@launch
                // On a TV the focus stays where it is, and the page with it.
                if (isTv) return@launch
                // The list has them from the next frame on.
                withFrameNanos {}
                list.animateScrollToItem(now.placeOfUpcoming(), -barHeight)
            }
        }
        LazyColumn(
            Modifier.fillMaxSize(), list, contentPadding = PaddingValues(bottom = 40.dp), verticalArrangement = Arrangement.spacedBy(sizes.rowGap),
            cacheWindow = Ahead,
        ) {
            item("title") {
                val window = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
                Box(Modifier.fillMaxWidth()) {
                    if (!sizes.isTv) Backdrop(art, Modifier.fillMaxWidth().aspectRatio(1.15f).align(Alignment.TopCenter))
                    Header(model, page, focus, ::openNext, Modifier.padding(top = if (sizes.isTv) window * 0.3f else window * 0.2f))
                }
            }
            if (page.versions.size > 1) item("versions") { Versions(model, page, focus) }
            if (page.seasons.isNotEmpty()) {
                seasons(model, page, focus, navigator)
            } else if (page.card.kind == ItemKind.SHOW && model.busy) {
                item("episodes") { Loading(Modifier.height(160.dp)) }
            }
            if (page.titles.isNotEmpty()) {
                item("titles") { CardStrip(tr("Movies & Shows"), "titles", page.titles, focus) }
            } else if (page.card.kind == ItemKind.COLLECTION) {
                item("titles") {
                    if (model.busy) Loading(Modifier.height(160.dp)) else {
                        Label(
                            if (page.titlesFailed) tr("Couldn't load what is in this collection") else tr("Nothing here yet"),
                            Modifier.padding(horizontal = sizes.sideMargin), color = colors.textSecondary,
                        )
                    }
                }
            }
            if (page.cast.isNotEmpty()) item("cast") { Cast(page.cast, focus) }
        }
        if (!sizes.isTv) {
            StatusBarShade(list.isPast(120.dp)) {
                Box(Modifier.height(60.dp).padding(start = 68.dp, end = 16.dp), Alignment.CenterStart) {
                    Label(page.card.title, style = fonts.label)
                }
            }
            RoundButton(R.drawable.ic_arrow_left, tr("Back"), { navigator.back() }, Modifier.statusBarsPadding().padding(8.dp))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Header(model: DetailsModel, page: Details, focus: FocusKeeper, openNext: (String) -> Unit, modifier: Modifier) = Column(
    modifier.padding(horizontal = sizes.sideMargin).widthIn(max = 640.dp), Arrangement.spacedBy(12.dp),
) {
    val card = page.card
    page.show?.let { Label(listOfNotNull(it, page.number).joinToString("  •  "), style = fonts.label, color = colors.textSecondary) }
    TitleArt(page.facts, card.title)
    FactsLine(page.facts)
    // Several versions get a row of their own to choose from.
    page.versions.singleOrNull()?.detail?.ifEmpty { null }?.let { Label(it, style = fonts.small, color = colors.textMuted) }
    val navigator = LocalNavigator.current
    fun play(fromStart: Boolean) {
        model.order(fromStart)?.let(navigator::play)
    }
    FlowRow(
        Modifier.plays { play(false) }.offset(x = (-3).dp), Arrangement.spacedBy(5.dp), itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        PillButton(
            card.playName(), dropUnlessResumed { play(false) }, Modifier.keepsFocus(focus, "play", first = true),
            R.drawable.ic_play_filled, filled = true,
        )
        if (card.progress != null) {
            RoundButton(
                R.drawable.ic_rotate_ccw, tr("Play from the start"), dropUnlessResumed { play(true) },
                Modifier.keepsFocus(focus, "restart").plays { play(true) },
            )
        }
        val watched = if (card.played) colors.success else colors.text
        RoundButton(
            R.drawable.ic_check, if (card.played) tr("Mark as unwatched") else tr("Mark as watched"), { model.setWatched(!card.played) },
            Modifier.keepsFocus(focus, "watched"), watched,
        )
        val loved = if (card.favorite) Color(0xFFF43F5E) else colors.text
        RoundButton(
            if (card.favorite) R.drawable.ic_heart_filled else R.drawable.ic_heart,
            if (card.favorite) tr("Remove from favorites") else tr("Add to favorites"), { model.setFavorite(!card.favorite) },
            Modifier.keepsFocus(focus, "favorite"), loved,
        )
        if (card.kind == ItemKind.MOVIE || card.kind == ItemKind.EPISODE) DownloadButton(model, page, Modifier.keepsFocus(focus, "download"))
        if (!sizes.isTv) PlayOnButton(model, card)
        card.server?.let { Label(it, Modifier.padding(start = 6.dp), fonts.small, colors.textMuted) }
    }
    card.progress?.let {
        Column(Modifier.widthIn(max = 320.dp), Arrangement.spacedBy(6.dp)) {
            ProgressBar(it)
            card.minutesLeft?.let { left -> Label(trf("{} left", duration(left)), style = fonts.small, color = colors.textMuted) }
        }
    }
    page.facts.tagline?.let { Label(it, style = fonts.label, color = colors.textSecondary, lines = 2) }
    if (page.facts.overview.isNotEmpty()) LongText(page.facts.overview, 4, Modifier.keepsFocus(focus, "overview").plays { play(false) })
    page.next?.let { next ->
        Row(
            Modifier.offset(x = (-8).dp).keepsFocus(focus, "next").pressable(CardShape, { openNext(next.season) }, grow = 1f)
                .padding(horizontal = 8.dp, vertical = 4.dp),
            Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
        ) {
            Glyph(R.drawable.ic_clock, colors.textSecondary, 16.dp)
            Column {
                Label(next.line, style = fonts.label)
                Label(next.name, style = fonts.small, color = colors.textMuted)
            }
        }
    }
    if (page.facts.genres.isNotEmpty()) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            page.facts.genres.forEach { Label(it, style = fonts.small, color = colors.textMuted) }
        }
    }
    Column {
        Credits(tr("Directed by"), "director", page.directors, focus)
        Credits(tr("Written by"), "writer", page.writers, focus)
        Credits(tr("Cinematography"), "cinematographer", page.cinematographers, focus)
    }
}

/** Keeps the chosen file on this device, or shows what can be done with it there. */
@Composable
private fun DownloadButton(model: DetailsModel, page: Details, modifier: Modifier) {
    val downloader = LocalDownloader.current
    val kept by model.core.downloads.list.collectAsStateWithLifecycle()
    val here = kept.orEmpty().of(page.card, model.version)
    if (here == null) {
        val get = { downloader.get(listOf(page.card.key), model.version, page.generation) }
        return RoundButton(R.drawable.ic_cloud_download, tr("Download"), get, modifier)
    }
    val (icon, name) = here.label()
    val tint = when (here.state) {
        DownloadState.DONE -> colors.success
        DownloadState.FAILED -> colors.error
        else -> colors.text
    }
    RoundButton(icon, name, { downloader.open(here) }, modifier, tint)
    if (here.state == DownloadState.RUNNING) Label("${here.percent}%", style = fonts.small, color = colors.textSecondary)
}

/** All of the season's episodes that aren't on the list yet. */
@Composable
private fun SeasonButton(model: DetailsModel, page: Details, focus: FocusKeeper) {
    val downloader = LocalDownloader.current
    val kept by model.core.downloads.list.collectAsStateWithLifecycle()
    val missing = page.episodes.map { it.card }.filter { kept.orEmpty().of(it) == null }
    if (kept == null || missing.isEmpty()) return
    PillButton(
        tr("Download season"), { downloader.get(missing.map { it.key }, page = page.generation) },
        Modifier.padding(horizontal = sizes.buttonMargin).keepsFocus(focus, "download-season"), R.drawable.ic_cloud_download,
    )
}

/** Plays the title on another device. It is there when one is. */
@Composable
private fun PlayOnButton(model: DetailsModel, card: Card) {
    val devices = model.core.devices
    // A PC that is opened while the page is on screen turns up too.
    val ids = devices.known.map { it.id }
    LaunchedEffect(ids) { model.askWhere() }
    if (model.where.isEmpty()) return
    var open by remember { mutableStateOf(false) }
    RoundButton(R.drawable.ic_monitor_smartphone, tr("Play on"), { open = true })
    if (!open) return
    LaunchedEffect(Unit) { model.askWhere() }
    val navigator = LocalNavigator.current
    PlayOnDialog(model.where, now = null, onClose = { open = false }) { device ->
        model.order(fromStart = false)?.let {
            devices.play(it, Shown(card.title, card.subtitle, card.poster), device)
            navigator.remote(device)
        }
    }
}

/** Who did one part of the work. Each name opens that person's page. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Credits(work: String, id: String, people: List<Person>, focus: FocusKeeper) {
    if (people.isEmpty()) return
    val navigator = LocalNavigator.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(2.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        Label(work, Modifier.padding(end = 6.dp), fonts.small, colors.textMuted)
        people.take(MOST_CREDITED).forEachIndexed { i, person ->
            Label(
                person.key.name,
                Modifier.keepsFocus(focus, "$id/$i").pressable(CardShape, dropUnlessResumed { navigator.open(person) })
                    .padding(horizontal = 6.dp, vertical = 8.dp),
                fonts.small,
            )
        }
    }
}

@Composable
private fun Versions(model: DetailsModel, page: Details, focus: FocusKeeper) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val navigator = LocalNavigator.current
    Label(tr("Versions"), Modifier.padding(horizontal = sizes.sideMargin), fonts.section)
    LazyRow(contentPadding = PaddingValues(horizontal = sizes.buttonMargin), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        itemsIndexed(page.versions) { i, version ->
            val name = listOfNotNull(version.server, version.detail.ifEmpty { version.name }).joinToString(" • ")
            val pick = { model.picked = version.key }
            val plays = Modifier.plays {
                pick()
                model.order(fromStart = false)?.let(navigator::play)
            }
            Chip(name, version.key == model.version, pick, plays.keepsFocus(focus, "version/$i"))
        }
    }
}

/** Where [DetailsScreen] and [seasons] put the heading of what is still to come. */
private fun Details.placeOfUpcoming(): Int {
    val above = if (versions.size > 1) 3 else 2
    return above + when {
        episodes.isNotEmpty() -> 2 + episodes.size
        seasons.none { it.key == season && it.unreleased } -> 1
        else -> 0
    }
}

private fun androidx.compose.foundation.lazy.LazyListScope.seasons(model: DetailsModel, page: Details, focus: FocusKeeper, navigator: Navigator) {
    item("seasons") {
        val scope = rememberCoroutineScope()
        val owner = LocalLifecycleOwner.current
        LazyRow(contentPadding = PaddingValues(horizontal = sizes.buttonMargin), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            items(page.seasons, { it.key }) {
                val plays = Modifier.plays {
                    scope.launch {
                        val episode = model.startOf(it.key) ?: return@launch
                        // Its episodes may have taken a while, and something else been opened.
                        if (owner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) navigator.play(episode)
                    }
                }
                Chip(it.name, it.key == page.season, { model.select(it.key) }, plays.keepsFocus(focus, "season/${it.key}"), R.drawable.ic_clock.takeIf { _ -> it.unreleased })
            }
        }
    }
    if (page.episodes.isNotEmpty()) {
        episodes(model, page, focus, navigator)
    } else if (page.seasons.none { it.key == page.season && it.unreleased }) {
        item("episodes") {
            if (model.busy) {
                Loading(Modifier.height(160.dp))
            } else {
                PillButton(tr("Try again"), model::load, Modifier.padding(horizontal = sizes.buttonMargin), R.drawable.ic_refresh_cw)
            }
        }
    }
    if (page.upcoming.isEmpty()) return
    item("upcoming") { Label(tr("Not out yet"), Modifier.padding(horizontal = sizes.sideMargin), fonts.section) }
    items(page.upcoming, { "upcoming/${it.number}" }) { UpcomingLine(it, Modifier.keepsFocus(focus, "upcoming/${it.number}")) }
}

private fun androidx.compose.foundation.lazy.LazyListScope.episodes(model: DetailsModel, page: Details, focus: FocusKeeper, navigator: Navigator) {
    item("download-season") { SeasonButton(model, page, focus) }
    item("strip") {
        if (sizes.isTv) {
            val cards = remember(page.episodes) { page.episodes.map { it.card.copy(title = it.name(), subtitle = it.minutes?.let(::duration).orEmpty()) } }
            CardStrip(tr("Episodes"), "episodes", cards, focus, wide = true)
        }
    }
    items(page.episodes, { it.card.id }) { episode ->
        if (!sizes.isTv) EpisodeLine(model.core, episode, navigator)
    }
}

private fun Episode.name() = listOfNotNull(number?.toString(), card.title).joinToString(". ")

@Composable
private fun EpisodeLine(core: AppCore, episode: Episode, navigator: Navigator) = Row(
    Modifier
        .pressable(CardShape, { navigator.open(episode.card) }, { navigator.openMenu(episode.card) }, grow = 1f)
        .fillMaxWidth()
        .padding(horizontal = sizes.sideMargin),
    Arrangement.spacedBy(12.dp),
) {
    val kept by core.downloads.list.collectAsStateWithLifecycle()
    val here = kept.orEmpty().of(episode.card)
    Box(Modifier.width(132.dp).aspectRatio(16f / 9f).clip(CardShape)) {
        Picture(episode.card.wide, 132.dp, Modifier.fillMaxSize(), fallback = episode.card.wideFallback)
        episode.card.progress?.let { ProgressBar(it, Modifier.align(Alignment.BottomCenter).padding(6.dp)) }
    }
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Label(episode.name(), Modifier.weight(1f, fill = false), fonts.label)
            if (episode.card.played) Glyph(R.drawable.ic_check, colors.success, 14.dp)
            if (here != null) {
                val done = here.state == DownloadState.DONE
                Glyph(if (done) R.drawable.ic_hard_drive else R.drawable.ic_cloud_download, if (done) colors.success else colors.textMuted, 14.dp)
            }
        }
        episode.minutes?.let { Label(duration(it), style = fonts.small, color = colors.textMuted) }
        Label(episode.overview, style = fonts.small, color = colors.textSecondary, lines = 2)
    }
}

/** An episode there is nothing to play of yet. Pressed, it shows all of what it is about. */
@Composable
private fun UpcomingLine(episode: Upcoming, modifier: Modifier) {
    var all by remember { mutableStateOf(false) }
    Row(
        modifier.pressable(CardShape, { all = !all }, grow = 1f).fillMaxWidth().padding(horizontal = sizes.sideMargin),
        Arrangement.spacedBy(12.dp),
    ) {
        Picture(
            episode.picture, 132.dp, Modifier.width(132.dp).aspectRatio(16f / 9f).clip(CardShape).alpha(0.55f),
            fallback = episode.fallback, missing = R.drawable.ic_tv,
        )
        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
            Label("${episode.number}  •  ${episode.title}", style = fonts.label)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Glyph(R.drawable.ic_clock, colors.textSecondary, 13.dp)
                Label(episode.day, style = fonts.small, color = colors.textSecondary)
            }
            if (episode.overview.isNotEmpty()) {
                Label(episode.overview, style = fonts.small, color = colors.textSecondary, lines = if (all) Int.MAX_VALUE else 2)
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Cast(people: List<Person>, focus: FocusKeeper) = Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
    val navigator = LocalNavigator.current
    Label(tr("Cast"), Modifier.padding(horizontal = sizes.sideMargin), fonts.section)
    LazyRow(
        contentPadding = PaddingValues(horizontal = sizes.sideMargin), horizontalArrangement = Arrangement.spacedBy(14.dp), cacheWindow = Ahead,
    ) {
        itemsIndexed(people.take(MOST_CAST)) { i, person ->
            Column(
                Modifier.keepsFocus(focus, "person/$i").pressable(CardShape, dropUnlessResumed { navigator.open(person) }).width(84.dp)
                    .padding(vertical = 4.dp),
                Arrangement.spacedBy(4.dp),
                Alignment.CenterHorizontally,
            ) {
                Box(Modifier.size(72.dp).clip(CircleShape), Alignment.Center) {
                    Picture(person.image, 72.dp, Modifier.fillMaxSize())
                    if (person.image == null) Glyph(R.drawable.ic_user, colors.textFaint, 26.dp)
                }
                Label(person.key.name, style = fonts.small, align = TextAlign.Center)
                person.role?.let { Label(it, style = fonts.small, color = colors.textMuted, align = TextAlign.Center) }
            }
        }
    }
}
