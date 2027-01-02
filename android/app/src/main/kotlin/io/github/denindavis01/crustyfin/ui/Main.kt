package io.github.denindavis01.crustyfin.ui

import androidx.activity.BackEventCompat
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.animateDp
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.core.Person
import io.github.denindavis01.crustyfin.core.PersonKey
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.core.LibraryKind
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.tr
import kotlinx.coroutines.delay
import kotlinx.serialization.Serializable

@Serializable object HomeRoute

/** Without an id, the first library. */
@Serializable data class LibraryRoute(val id: String? = null)

@Serializable object SearchRoute

@Serializable object SettingsRoute

@Serializable object PlayerSettingsRoute

@Serializable object DownloadsRoute

/** Signing in to another profile, or with [link] adding a server to the Unified Library. */
@Serializable data class SignInRoute(val serverId: String? = null, val link: Boolean = false)

/** An [ItemKey]: enough to open the page again after the system closed the app. */
@Serializable data class DetailsRoute(
    val serverId: String,
    val userId: String,
    val itemId: String,
    val seriesId: String? = null,
    val seasonId: String? = null,
) {
    constructor(key: ItemKey) : this(key.serverId, key.userId, key.itemId, key.seriesId, key.seasonId)

    val key get() = ItemKey(serverId, userId, itemId, seriesId, seasonId)
}

/** A [PersonKey], with their picture from the title they were credited on. */
@Serializable data class PersonRoute(val serverId: String, val personId: String, val name: String, val image: String? = null) {
    val key get() = PersonKey(serverId, personId, name)
}

/** What another device plays, and its buttons. */
@Serializable data class RemoteRoute(val id: String, val name: String)

/** What a card's menu is about. */
private class MenuFor(val card: Card, val section: HomeSection?)

/** Where cards lead. */
@Stable
class Navigator(private val nav: NavHostController, private val core: AppCore, private val onPlay: (PlayOrder) -> Unit) {
    private var menu by mutableStateOf<Any?>(null)

    /** Loads the pages of these, as one of them may be opened next. */
    suspend fun makeReady(keys: List<ItemKey>) = core.ask { loadAhead(keys) }

    fun open(key: ItemKey) = nav.navigate(DetailsRoute(key))
    fun open(card: Card) = open(card.key)
    fun open(person: Person) = person.key.run { nav.navigate(PersonRoute(serverId, personId, name, person.image)) }
    fun library(id: String) = top(LibraryRoute(id))
    fun play(order: PlayOrder) = onPlay(order)

    /** As its page's Play button does. */
    fun play(card: Card) = play(PlayOrder(card.key))
    fun remote(device: RemoteDevice) = nav.navigate(RemoteRoute(device.id, device.name)) {
        // From one device's page to another's.
        popUpTo<RemoteRoute> { inclusive = true }
    }
    fun openMenu(card: Card, section: HomeSection? = null) {
        menu = MenuFor(card, section)
    }

    /** Switches to one of the main screens, all of which go back to Home. */
    fun top(route: Any) = nav.navigate(route) {
        popUpTo<HomeRoute> { inclusive = route == HomeRoute }
        launchSingleTop = true
    }

    fun signIn(serverId: String? = null, link: Boolean = false) = nav.navigate(SignInRoute(serverId, link))
    fun playerSettings() = nav.navigate(PlayerSettingsRoute)
    fun back() = nav.popBackStack()

    /** Unless someone just left it. */
    fun closeRemote() = nav.popBackStack<RemoteRoute>(inclusive = true)

    @Composable
    fun Menu(core: AppCore) {
        (menu as? MenuFor)?.let { CardMenu(core, it.card, it.section, this) { menu = null } }
    }
}

val LocalNavigator = compositionLocalOf<Navigator> { error("No navigator") }

/** The TV's side menu, which Back leads to. */
@Stable
class RailState {
    val requester = FocusRequester()
    var focused by mutableStateOf(false)
}

private class Destination(@param:DrawableRes val icon: Int, val name: String, val route: Any)

/** [onSignIn] is there when the server turned the sign-in down: then only what is on this device works. */
@Composable
fun Main(app: AppModel, accounts: Accounts, onSignIn: (() -> Unit)? = null, onPlay: (PlayOrder) -> Unit) {
    val core = app.core
    val devices = core.devices
    val nav = rememberNavController()
    val navigator = remember(nav) { Navigator(nav, core, onPlay) }
    val libraries by app.libraries.collectAsStateWithLifecycle()
    val entry by nav.currentBackStackEntryAsState()
    val here = entry?.destination
    val under = listOf(DetailsRoute::class, PersonRoute::class, SignInRoute::class, PlayerSettingsRoute::class)
    val isTop = here != null && under.none { here.hasRoute(it) }
    val libraryHere = entry?.takeIf { here?.hasRoute<LibraryRoute>() == true }?.toRoute<LibraryRoute>()

    fun isHere(route: Any) = when (route) {
        HomeRoute -> here?.hasRoute<HomeRoute>() == true
        SearchRoute -> here?.hasRoute<SearchRoute>() == true
        DownloadsRoute -> here?.hasRoute<DownloadsRoute>() == true
        SettingsRoute -> here?.hasRoute<SettingsRoute>() == true
        is LibraryRoute -> libraryHere != null && (route.id == null || route.id == libraryHere.id)
        else -> false
    }

    val screens: @Composable (Modifier) -> Unit = { modifier ->
        // A page never lets the one behind it show through. It fades in over it, and out again.
        NavHost(
            nav, HomeRoute, modifier,
            enterTransition = { fadeIn(tween(PAGE_MILLIS)) },
            exitTransition = { ExitTransition.KeepUntilTransitionsFinished },
            popEnterTransition = { EnterTransition.None },
            popExitTransition = { fadeOut(tween(PAGE_MILLIS)) },
            // While a finger swipes back it follows the finger, and uncovers the page behind.
            predictivePopEnterTransition = { edge -> slideInHorizontally(Followed) { if (edge == BackEventCompat.EDGE_RIGHT) it / 6 else -it / 6 } },
            predictivePopExitTransition = { edge -> slideOutHorizontally(Followed) { if (edge == BackEventCompat.EDGE_RIGHT) -it else it } },
        ) {
            page<HomeRoute> { HomeScreen(viewModel { HomeModel(core) }, accounts) }
            page<LibraryRoute> { at ->
                val id = at.toRoute<LibraryRoute>().id
                LibraryScreen(viewModel { LibraryModel(core, id) }, libraries)
            }
            page<SearchRoute> { SearchScreen(viewModel { SearchModel(core) }) }
            page<SettingsRoute> { SettingsScreen(app, accounts) }
            page<PlayerSettingsRoute> { PlayerSettingsScreen(core) }
            page<DownloadsRoute> { DownloadsScreen(core, onSignIn) }
            page<DetailsRoute> { at ->
                val key = at.toRoute<DetailsRoute>().key
                DetailsScreen(viewModel { DetailsModel(core, key, at.savedStateHandle) })
            }
            page<PersonRoute> { at ->
                val route = at.toRoute<PersonRoute>()
                PersonScreen(viewModel { PersonModel(core, route.key, route.image) })
            }
            page<RemoteRoute> { at ->
                val route = at.toRoute<RemoteRoute>()
                RemoteScreen(viewModel { RemoteModel(core, route.id, route.name) }, core)
            }
            page<SignInRoute> { at ->
                val route = at.toRoute<SignInRoute>()
                SignInScreen(core, accounts, serverId = route.serverId, link = route.link, onDone = navigator::back)
            }
        }
    }

    val downloader = rememberDownloader(core)
    val kept by core.downloads.list.collectAsStateWithLifecycle()
    val health = accounts.servers.mapNotNull { it.health }
    LaunchedEffect(health, kept == null, entry) {
        // Read here: the first screen can come between drawing and this, and then `here` is still empty.
        val at = entry?.destination
        if (app.isPlaced || at == null || kept == null) return@LaunchedEffect
        val atHome = at.hasRoute<HomeRoute>()
        val away = health.isNotEmpty() && health.all { it == ServerHealth.OFFLINE || it == ServerHealth.NEEDS_SIGN_IN }
        if (onSignIn == null && !away && health.none { it == ServerHealth.ONLINE } && atHome) return@LaunchedEffect
        // Only at the start: nobody is moved from where they are.
        app.isPlaced = true
        val hasSome = kept.orEmpty().any { it.state == DownloadState.DONE }
        if (hasSome && (away || onSignIn != null) && atHome) navigator.top(DownloadsRoute)
    }

    val reachable = remember(accounts) { accounts.servers.filter { it.health == ServerHealth.ONLINE }.map { it.id }.toSet() }
    CompositionLocalProvider(LocalNavigator provides navigator, LocalDownloader provides downloader, LocalReachable provides reachable) {
        if (sizes.isTv) {
            val rail = remember { RailState() }
            Row(Modifier.fillMaxSize()) {
                if (isTop) {
                    val places = buildList {
                        add(Destination(R.drawable.ic_search, tr("Search"), SearchRoute))
                        add(Destination(R.drawable.ic_home, tr("Home"), HomeRoute))
                        libraries.forEach { add(Destination(it.kind.icon(), it.name, LibraryRoute(it.id))) }
                        add(Destination(R.drawable.ic_cloud_download, tr("Downloads"), DownloadsRoute))
                        add(Destination(R.drawable.ic_settings, tr("Settings"), SettingsRoute))
                    }
                    Rail(rail, places, ::isHere, navigator::top)
                }
                screens(Modifier.weight(1f).fillMaxHeight().focusGroup())
            }
            // Registered after the screens, so it comes before going back a screen.
            BackHandler(isTop && !rail.focused) { rail.requester.take() }
        } else {
            val owner = LocalLifecycleOwner.current
            LaunchedEffect(Unit) { owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) { devices.watch() } }
            LaunchedEffect(devices.opening) {
                devices.opening?.let(navigator::remote)
                devices.opening = null
            }
            val onRemote = here?.hasRoute<RemoteRoute>() == true
            val line = devices.playing.takeIf { !onRemote }
            val density = LocalDensity.current
            SideEffect {
                app.messagePlace.atTop = onRemote
                if (line == null) app.messagePlace.raised = 0.dp
            }
            Column(Modifier.fillMaxSize()) {
                screens(Modifier.weight(1f).fillMaxWidth())
                if (onRemote) return@Column
                line?.let {
                    val raises = Modifier.onSizeChanged { size -> app.messagePlace.raised = with(density) { size.height.toDp() } }
                    PlayingLine(it, raises) { navigator.remote(it) }
                }
                val places = listOf(
                    Destination(R.drawable.ic_home, tr("Home"), HomeRoute),
                    Destination(R.drawable.ic_film, tr("Library"), LibraryRoute()),
                    Destination(R.drawable.ic_search, tr("Search"), SearchRoute),
                    Destination(R.drawable.ic_cloud_download, tr("Downloads"), DownloadsRoute),
                    Destination(R.drawable.ic_settings, tr("Settings"), SettingsRoute),
                )
                BottomBar(places, ::isHere, navigator::top)
            }
        }
        navigator.Menu(core)
        downloader.Dialogs(navigator)
    }
}

private const val PAGE_MILLIS = 220

/** Evenly, so that the page stays under the finger. */
private val Followed = tween<IntOffset>(300, easing = LinearEasing)

private inline fun <reified T : Any> NavGraphBuilder.page(noinline content: @Composable (NavBackStackEntry) -> Unit) = composable<T> { at ->
    // Like the corners of the screen it was, once it leaves.
    val corner by transition.animateDp({ tween(PAGE_MILLIS, easing = LinearOutSlowInEasing) }, label = "corner") {
        if (it == EnterExitState.PostExit) 24.dp else 0.dp
    }
    Box(
        Modifier.fillMaxSize().graphicsLayer {
            shape = RoundedCornerShape(corner)
            clip = corner > 0.dp
        }.background(colors.canvas),
    ) { content(at) }
}

fun LibraryKind.icon() = when (this) {
    LibraryKind.MOVIES -> R.drawable.ic_film
    LibraryKind.SHOWS -> R.drawable.ic_tv
    LibraryKind.YOU_TUBE -> R.drawable.ic_video
    LibraryKind.OTHER -> R.drawable.ic_layers
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun Rail(state: RailState, places: List<Destination>, isHere: (Any) -> Boolean, onGo: (Any) -> Unit) {
    val current = remember { FocusRequester() }
    val width by animateDpAsState(if (state.focused) 208.dp else 72.dp, label = "rail")
    Column(
        Modifier
            .width(width)
            .fillMaxHeight()
            .background(if (state.focused) colors.recessed else colors.canvas)
            .onFocusChanged { state.focused = it.hasFocus }
            .focusRequester(state.requester)
            // Coming in from anywhere lands on the screen that is open.
            .focusProperties { onEnter = { current.take() } }
            .focusGroup()
            .padding(horizontal = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
    ) {
        places.forEach { place ->
            val here = isHere(place.route)
            val ink = if (here) colors.text else colors.textMuted
            Row(
                Modifier
                    .then(if (here) Modifier.focusRequester(current) else Modifier)
                    .semantics {
                        selected = here
                        contentDescription = place.name
                    }
                    .pressable(CircleShape, { onGo(place.route) }, grow = 1f)
                    .fillMaxWidth()
                    .height(46.dp)
                    .background(if (here) colors.pill else colors.canvas.copy(alpha = 0f), CircleShape)
                    .padding(horizontal = 14.dp),
                Arrangement.spacedBy(14.dp),
                Alignment.CenterVertically,
            ) {
                Glyph(place.icon, ink, 20.dp)
                if (state.focused) Label(place.name, style = fonts.label, color = ink)
            }
        }
    }
}

@Composable
private fun BottomBar(places: List<Destination>, isHere: (Any) -> Boolean, onGo: (Any) -> Unit) {
    Column(Modifier.fillMaxWidth().background(colors.recessed)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
        Row(Modifier.fillMaxWidth().navigationBarsPadding().height(60.dp)) {
            places.forEach { place ->
                val here = isHere(place.route)
                val ink = if (here) colors.text else colors.textMuted
                Column(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .semantics(mergeDescendants = true) { selected = here }
                        .pressable(RectangleShape, { onGo(place.route) }, grow = 1f),
                    Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
                    Alignment.CenterHorizontally,
                ) {
                    Glyph(place.icon, ink, 20.dp)
                    Label(place.name, style = fonts.small, color = ink)
                }
            }
        }
    }
}

private class Action(@param:DrawableRes val icon: Int, val name: String, val run: () -> Unit)

/** What holding a card, or the remote's menu button, offers. */
@Composable
private fun CardMenu(core: AppCore, card: Card, section: HomeSection?, navigator: Navigator, onClose: () -> Unit) {
    val key = card.key
    val downloader = LocalDownloader.current
    val kept by core.downloads.list.collectAsStateWithLifecycle()
    val actions = buildList {
        add(Action(R.drawable.ic_play_filled, card.playName()) { navigator.play(card) })
        add(Action(R.drawable.ic_info, tr("Details")) { navigator.open(key) })
        val show = key.seriesId
        if (card.kind == ItemKind.EPISODE && show != null) {
            add(Action(R.drawable.ic_tv, tr("Go to the show")) { navigator.open(key.copy(itemId = show, seriesId = null, seasonId = null)) })
        }
        add(Action(R.drawable.ic_check, if (card.played) tr("Mark as unwatched") else tr("Mark as watched")) {
            core.act { setWatched(key, !card.played) }
        })
        if (card.kind == ItemKind.MOVIE || card.kind == ItemKind.EPISODE) {
            val here = kept.orEmpty().of(card)
            add(
                if (here == null) {
                    Action(R.drawable.ic_cloud_download, tr("Download")) { downloader.get(listOf(key)) }
                } else {
                    here.label().let { (icon, name) -> Action(icon, name) { downloader.open(here) } }
                },
            )
        }
        val heart = if (card.favorite) R.drawable.ic_heart_filled else R.drawable.ic_heart
        add(Action(heart, if (card.favorite) tr("Remove from favorites") else tr("Add to favorites")) {
            core.act { setFavorite(key, !card.favorite) }
        })
        if (section == HomeSection.CONTINUE_WATCHING || section == HomeSection.NEXT_UP) {
            val name = if (section == HomeSection.NEXT_UP) tr("Remove from Next Up") else tr("Remove from Continue Watching")
            add(Action(R.drawable.ic_x, name) { core.act { removeFromRow(key, section) } })
        }
    }
    MenuDialog(card.title, onClose) { first ->
        actions.forEachIndexed { i, action ->
            MenuLine(action.name, if (i == 0) first else Modifier, action.icon) {
                onClose()
                action.run()
            }
        }
    }
}

fun Card.playName() = if (progress == null) tr("Play") else tr("Resume")

/** A short list to choose from. The part given `first` starts with the focus. */
@Composable
fun MenuDialog(title: String, onClose: () -> Unit, scrolls: Boolean = true, lines: @Composable ColumnScope.(first: Modifier) -> Unit) {
    Dialog(onClose) {
        val first = remember { FocusRequester() }
        LaunchedEffect(Unit) { first.take() }
        val shape = RoundedCornerShape(20.dp)
        Column(
            Modifier
                .widthIn(max = 380.dp)
                .fillMaxWidth()
                .background(colors.raised, shape)
                .border(1.dp, colors.border, shape)
                .padding(12.dp),
        ) {
            Label(title, Modifier.padding(horizontal = 12.dp, vertical = 10.dp), fonts.section, lines = 2)
            Column(if (scrolls) Modifier.verticalScroll(rememberScrollState()) else Modifier) { lines(Modifier.focusRequester(first)) }
        }
    }
}

/** The [chosen] one of several has a tick. [detail] says more, such as why it can't be chosen. */
@Composable
fun MenuLine(
    name: String,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    detail: String? = null,
    chosen: Boolean = false,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = Row(
    modifier
        .semantics(mergeDescendants = true) { if (chosen) selected = true }
        .pressable(CardShape, onClick, enabled = enabled, grow = 1f)
        .fillMaxWidth()
        .heightIn(min = 48.dp)
        .padding(horizontal = 12.dp, vertical = 6.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    icon?.let { Glyph(it, if (enabled) colors.textSecondary else colors.textFaint) }
    Column(Modifier.weight(1f)) {
        Label(name, style = fonts.label, color = if (enabled) colors.text else colors.textMuted, lines = 2)
        detail?.let { Label(it, style = fonts.small, color = colors.textMuted, lines = 2) }
    }
    if (chosen) Glyph(R.drawable.ic_check, colors.text, 16.dp)
}

/** Where messages stand: at the bottom, higher by what is shown above the bottom bar, or at the top. */
@Stable
class MessagePlace {
    var raised by mutableStateOf(0.dp)
    var atTop by mutableStateOf(false)
}

/** Shows what the core and the app have to say, one at a time. */
@Composable
fun BoxScope.Messages(core: AppCore, at: MessagePlace? = null) {
    var shown by remember { mutableStateOf<CoreEvent.Message?>(null) }
    var visible by remember { mutableStateOf(false) }
    var undoFocused by remember { mutableStateOf(false) }
    val undo = remember { FocusRequester() }
    val isTv = sizes.isTv
    val place = LocalFocusPlace.current
    fun hide() {
        if (undoFocused) place.comeBack()
        visible = false
    }
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(Unit) {
        // While the player is in front, it shows them. The screen under it is still "started" while it opens.
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            visible = false
            for (message in core.events.messages) {
                shown = message
                visible = true
                if (message.undo != null && isTv) {
                    // First the screen settles on what has the focus without the title taken off it.
                    delay(500)
                    undo.take()
                }
                delay(if (message.undo != null) 6_000 else 3_500)
                hide()
                delay(200)
            }
        }
    }
    BackHandler(undoFocused) { hide() }
    val margin = if (isTv) 28.dp else 76.dp
    val stands = if (at?.atTop == true) {
        // Below the name of the device.
        Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(16.dp).padding(top = 48.dp)
    } else {
        Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(16.dp).padding(bottom = margin + (at?.raised ?: 0.dp))
    }
    AnimatedVisibility(visible, stands, fadeIn(), fadeOut()) {
        val message = shown ?: return@AnimatedVisibility
        Row(
            Modifier
                .semantics { liveRegion = LiveRegionMode.Polite }
                .background(colors.raised, CircleShape)
                .border(1.dp, colors.borderStrong, CircleShape)
                .padding(start = 18.dp, end = 8.dp, top = 4.dp, bottom = 4.dp)
                .heightIn(min = 44.dp),
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            if (message.isError) {
                Glyph(R.drawable.ic_alert_circle, colors.error)
            } else {
                Glyph(R.drawable.ic_check, colors.success)
            }
            Label(message.text, Modifier.weight(1f, fill = false), fonts.label, lines = 2)
            val id = message.undo
            if (id == null) {
                Spacer(Modifier.width(8.dp))
            } else {
                PillButton(tr("Undo"), {
                    hide()
                    core.act { undo(id) }
                }, Modifier.focusRequester(undo).onFocusChanged { undoFocused = it.isFocused }.onArrows { hide() })
            }
        }
    }
}
