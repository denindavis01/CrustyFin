package io.github.denindavis01.crustyfin.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.Updates
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Choice
import io.github.denindavis01.crustyfin.core.ColorScheme
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.HomeSectionChoice
import io.github.denindavis01.crustyfin.core.Leaving
import io.github.denindavis01.crustyfin.core.PlaybackSettings
import io.github.denindavis01.crustyfin.core.Profile
import io.github.denindavis01.crustyfin.core.RemoteSetting
import io.github.denindavis01.crustyfin.core.Server
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlin.math.roundToInt

@Composable
fun SettingsScreen(app: AppModel, accounts: Accounts) {
    val core = app.core
    val navigator = LocalNavigator.current
    val focus = rememberFocusKeeper(accounts)
    var profile by remember { mutableStateOf<Profile?>(null) }
    var server by remember { mutableStateOf<Server?>(null) }
    var linking by remember { mutableStateOf<Server?>(null) }
    var leaving by remember { mutableStateOf<Leave?>(null) }
    val language by app.language.collectAsStateWithLifecycle()
    val home by app.home.collectAsStateWithLifecycle()
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    // Their names are in the app's language too.
    LaunchedEffect(language) {
        app.loadHome()
        core.events.attempt { playback = core.ask { playbackSettings() } }
    }
    // Only a TV can be controlled.
    var remote by remember { mutableStateOf<RemoteSetting?>(null) }
    if (sizes.isTv) LaunchedEffect(Unit) {
        core.events.keepLoaded({ it == CoreEvent.ServersChanged }) {
            core.events.attempt { remote = core.ask { remoteSetting() } }
        }
    }
    val updates = core.updates
    var looksForUpdates by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(Unit) { core.events.attempt { looksForUpdates = core.ask { looksForUpdates() } } }
    SettingsPage(tr("Settings"), focus) {
        panel(tr("Profiles")) {
            accounts.profiles.forEach {
                val here = it.serverId == accounts.active?.serverId && it.userId == accounts.active?.userId
                val on = accounts.servers.find { s -> s.id == it.serverId }?.label.orEmpty()
                val detail = when {
                    here -> "$on • ${tr("Signed in")}"
                    it.signedIn -> on
                    else -> "$on • ${tr("Needs its password")}"
                }
                val id = "profile/${it.serverId}/${it.userId}"
                key(id) { Line(it.name, detail, Modifier.keepsFocus(focus, id, here), R.drawable.ic_user) { profile = it } }
            }
            Line(tr("Add a profile"), tr("Switch between people or servers"), Modifier.keepsFocus(focus, "add"), R.drawable.ic_plus) { navigator.signIn() }
        }

        panel(tr("Servers")) {
            accounts.servers.forEach {
                key(it.id) {
                    val address = it.chosenAddress ?: it.addressInUse ?: it.address
                    Line(
                        it.label, if (it.chosenAddress == null) address else "$address • ${tr("Only this address")}", Modifier.keepsFocus(focus, "server/${it.id}"), R.drawable.ic_server,
                        end = { it.health?.let { health -> HealthDot(health) } },
                    ) { server = it }
                }
            }
            Line(tr("Add a server"), tr("Shows its libraries together with yours"), Modifier.keepsFocus(focus, "add-server"), R.drawable.ic_plus) {
                navigator.signIn(link = true)
            }
        }

        if (accounts.servers.size > 1) {
            panel(tr("Unified Library")) {
                Toggle(tr("Show all servers together"), tr("One library with every server's titles"), accounts.unified, "unified") {
                    core.act { setUnifiedLibrary(it) }
                }
                if (accounts.unified) {
                    Toggle(tr("Copy watched marks"), tr("A title counts as watched on every server that has it"), accounts.syncWatched, "sync-watched") {
                        core.act { setSync(it, accounts.syncFavorites) }
                    }
                    Toggle(tr("Copy favorites"), tr("Favorites are the same on every server"), accounts.syncFavorites, "sync-favorites") {
                        core.act { setSync(accounts.syncWatched, it) }
                    }
                    Toggle(
                        tr("Combine libraries of a kind"), tr("One Movies and one Shows library, whatever their names"),
                        accounts.combineByKind, "same-kind",
                    ) { core.act { setCombining(it, accounts.bestCopyOnly) } }
                    Toggle(
                        tr("Best quality only"), tr("Only the sharpest copy is offered, then the highest bitrate"),
                        accounts.bestCopyOnly, "best-only",
                    ) { core.act { setCombining(accounts.combineByKind, it) } }
                }
            }
        }

        playback?.let { now ->
            fun save(next: PlaybackSettings) {
                playback = next
                core.act { setPlaybackSettings(next) }
            }
            panel(tr("Playback")) {
                Setting("quality", tr("Video quality"), now.quality) { save(now.copy(quality = now.quality.copy(chosen = it))) }
                val about = tr("Original plays the file as it is. With a lower quality, the server converts bigger videos while you watch, which takes a fast enough server.")
                val refuse = now.onlyOriginal.map { trf("{} doesn't let your account convert video, so the original plays from there.", it) }
                (listOf(about) + refuse).forEach {
                    Label(it, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), fonts.small, colors.textMuted, lines = 4)
                }
                Setting("audio-language", tr("Sound language"), now.audioLanguage) { save(now.copy(audioLanguage = now.audioLanguage.copy(chosen = it))) }
                val within = if (sizes.isTv) tr("Seeking and skipping") else tr("Gestures, seeking and skipping")
                Line(tr("Player"), within, Modifier.keepsFocus(focus, "player"), end = { Glyph(R.drawable.ic_chevron_right, colors.textMuted) }) {
                    navigator.playerSettings()
                }
                Toggle(tr("Play the next episode"), tr("By itself, during the credits or at the end"), now.playNext, "play-next") { save(now.copy(playNext = it)) }
                remote?.let { control ->
                    Toggle(tr("Remote control"), tr("Your phone can play and control videos here"), control.on, "remote-control") {
                        // Turned on again, it starts anew.
                        remote = control.copy(on = it, blocked = emptyList())
                        core.act { setRemoteControl(it) }
                    }
                    if (control.on) control.blocked.forEach {
                        val why = trf("Remote control doesn't get through to {}. Its proxy may not allow WebSockets.", it)
                        Label(why, Modifier.padding(horizontal = 14.dp, vertical = 6.dp), fonts.small, colors.textMuted, lines = 3)
                    }
                }
            }
            panel(tr("Subtitles")) {
                Setting("subtitles", tr("Show subtitles"), now.subtitleMode) { save(now.copy(subtitleMode = now.subtitleMode.copy(chosen = it))) }
                Setting("subtitle-language", tr("Subtitle language"), now.subtitleLanguage) {
                    save(now.copy(subtitleLanguage = now.subtitleLanguage.copy(chosen = it)))
                }
                Setting("subtitle-size", tr("Size"), now.subtitleSize) { save(now.copy(subtitleSize = now.subtitleSize.copy(chosen = it))) }
                Setting("subtitle-background", tr("Behind the text"), now.subtitleBackground) {
                    save(now.copy(subtitleBackground = now.subtitleBackground.copy(chosen = it)))
                }
                Setting("subtitle-color", tr("Color"), now.subtitleColor) { save(now.copy(subtitleColor = now.subtitleColor.copy(chosen = it))) }
            }
        }

        panel(tr("Appearance")) {
            Appearance(app)
            home?.let { now ->
                Percent("card-size", tr("Card size"), CardSizes, now.cardPercent) { app.changeHome { copy(cardPercent = it) } }
            }
            language?.let { now ->
                val codes = listOf(null) + now.choices.map { it.code }
                val names = listOf(tr("Same as this device")) + now.choices.map { it.name }
                Setting("language", tr("Language"), Choice(names, codes.indexOf(now.chosen).coerceAtLeast(0).toUInt())) {
                    app.setLanguage(codes[it.toInt()])
                }
            }
        }

        home?.let { now ->
            panel(tr("Home")) {
                HomeRows(now.sections, focus, { change -> app.changeHome { copy(sections = sections.change()) } }) {
                    Percent("spotlight-size", tr("Spotlight size"), SpotlightSizes, now.spotlightPercent) { app.changeHome { copy(spotlightPercent = it) } }
                }
                if (now.sections.any { it.section == HomeSection.LIBRARIES && it.enabled }) now.libraries.forEach { library ->
                    Toggle(library.name, tr("Has a card on Home"), library.shown, "libraries/${library.id}") { on ->
                        app.changeHome { copy(libraries = libraries.map { if (it.id == library.id) it.copy(shown = on) else it }) }
                    }
                }
                if (now.sections.any { it.section == HomeSection.RECENT_LIBRARIES && it.enabled }) now.recentLibraries.forEach { library ->
                    Toggle(library.name, tr("Has a Recently Added row"), library.shown, "recent/${library.id}") { on ->
                        app.changeHome { copy(recentLibraries = recentLibraries.map { if (it.id == library.id) it.copy(shown = on) else it }) }
                    }
                }
                Toggle(tr("Hide watched"), tr("Leave what you have watched out of Home's Recently Added rows"), now.hideWatchedRecent, "hide-watched") {
                    app.changeHome { copy(hideWatchedRecent = it) }
                }
            }
        }

        panel(tr("About")) {
            Line("CrustyFin ${BuildConfig.VERSION_NAME}", tr("A Jellyfin client"), Modifier.keepsFocus(focus, "about"), R.drawable.ic_info) {}
            val (title, detail) = updates.shown()
            Line(title, detail, Modifier.keepsFocus(focus, "update"), R.drawable.ic_cloud_download) {
                if (updates.found == null) updates.check() else updates.open = true
            }
            looksForUpdates?.let { on ->
                Toggle(tr("Look for new versions"), tr("Once a day, on GitHub"), on, "look-for-updates") {
                    looksForUpdates = it
                    core.act { setLooksForUpdates(it) }
                }
            }
        }
    }

    leaving?.let { LeaveDialog(core, it) { leaving = null } }
    profile?.let { ProfileMenu(core, it, accounts, navigator, { leave -> leaving = leave }) { profile = null } }
    server?.let { ServerDialog(core, it, accounts, { leave -> leaving = leave }, onLink = { linking = it }) { server = null } }
    linking?.let { LinkMenu(core, it, accounts, navigator) { linking = null } }
}

/** What the line for new versions says. */
@Composable
private fun Updates.shown(): Pair<String, String> {
    val update = found
    val percent = progress
    return if (update == null) {
        tr("Check for updates") to when {
            checking -> tr("Checking…")
            isNewest -> tr("You have the newest version")
            else -> ""
        }
    } else {
        trf("Update to {}", update.version) to when {
            percent != null -> trf("Downloading… {}%", percent)
            ready != null -> tr("Downloaded")
            else -> update.megabytes()
        }
    }
}

/** How big cards can be, in percent. */
private val CardSizes = 50..130 step 10

/** And the spotlight. */
private val SpotlightSizes = 50..100 step 10

/** One of the settings with a few options. */
private class Setting(val name: String, val choice: Choice, val choose: (UInt) -> Unit)

private fun Choice.name() = options.getOrNull(chosen.toInt()).orEmpty()

/** The parts of a page of settings. Each line has an id, which keeps the focus. */
@Stable
class SettingsScope(private val list: LazyListScope, private val focus: FocusKeeper, private val onChoose: (String, Choice, (UInt) -> Unit) -> Unit) {
    /** What belongs together, under its name. */
    fun panel(name: String, lines: @Composable ColumnScope.() -> Unit) = list.item(name) {
        Label(name, Modifier.padding(start = 14.dp, top = 22.dp, bottom = 8.dp), fonts.label, colors.textMuted)
        Column(
            Modifier.fillMaxWidth().background(colors.surface, PanelShape).border(1.dp, colors.border, PanelShape).padding(4.dp),
            content = lines,
        )
    }

    @Composable
    fun Toggle(title: String, detail: String, on: Boolean, id: String, first: Boolean = false, onChange: (Boolean) -> Unit) =
        ToggleLine(title, detail, on, Modifier.keepsFocus(focus, id, first), onChange)

    /** Has a few options to choose from. */
    @Composable
    fun Setting(id: String, name: String, choice: Choice, choose: (UInt) -> Unit) =
        Line(name, choice.name(), Modifier.keepsFocus(focus, id)) { onChoose(name, choice, choose) }

    /** The same for a number, which is among the options even if it isn't one of the usual. */
    @Composable
    fun Number(id: String, name: String, usual: Iterable<Int>, now: UInt, say: (Int) -> String, choose: (UInt) -> Unit) {
        val all = (usual + now.toInt()).distinct().sorted()
        Setting(id, name, Choice(all.map(say), all.indexOf(now.toInt()).toUInt())) { choose(all[it.toInt()].toUInt()) }
    }

    @Composable
    fun Percent(id: String, name: String, usual: Iterable<Int>, now: UInt, choose: (UInt) -> Unit) = Number(id, name, usual, now, { "$it%" }, choose)
}

/** With [onBack] it has a way back at the top, for those without a button for it. */
@Composable
fun SettingsPage(title: String, focus: FocusKeeper, onBack: (() -> Unit)? = null, panels: SettingsScope.() -> Unit) {
    var choosing by remember { mutableStateOf<Setting?>(null) }
    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 680.dp).fillMaxSize(),
            contentPadding = PaddingValues(horizontal = if (sizes.isTv) 24.dp else 12.dp, vertical = sizes.topMargin),
        ) {
            item {
                Row(Modifier.statusBarsPadding(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    onBack?.let { RoundButton(R.drawable.ic_arrow_left, tr("Back"), it) }
                    Label(title, Modifier.padding(horizontal = if (onBack == null) 14.dp else 0.dp), fonts.title)
                }
            }
            SettingsScope(this, focus) { name, choice, choose -> choosing = Setting(name, choice, choose) }.panels()
        }
        StatusBarShade()
    }
    choosing?.let { setting ->
        MenuDialog(setting.name, { choosing = null }) { first ->
            setting.choice.options.forEachIndexed { i, option ->
                val chosen = i == setting.choice.chosen.toInt()
                MenuLine(option, if (chosen) first else Modifier, if (chosen) R.drawable.ic_check else null) {
                    choosing = null
                    setting.choose(i.toUInt())
                }
            }
        }
    }
}

val PanelShape = RoundedCornerShape(16.dp)
private val RowHeight = 58.dp

internal typealias Sections = List<HomeSectionChoice>

internal fun Sections.turned(section: HomeSection, on: Boolean) = map { if (it.section == section) it.copy(enabled = on) else it }

/** Puts [section] behind the row [after], or first. The spotlight, which isn't a row, keeps its place. */
internal fun Sections.moved(section: HomeSection, after: HomeSection?): Sections {
    val (moving, others) = filter { it.section != HomeSection.SPOTLIGHT }.partition { it.section == section }
    val at = others.indexOfFirst { it.section == after } + 1
    val rows = (others.take(at) + moving + others.drop(at)).iterator()
    return map { if (it.section == HomeSection.SPOTLIGHT) it else rows.next() }
}

/** Which rows Home has, and their order. A finger drags a row by its handle; a remote picks it up there, moves it and puts it down. */
@Composable
private fun HomeRows(
    sections: Sections, focus: FocusKeeper, save: (Sections.() -> Sections) -> Unit, underSpotlight: @Composable () -> Unit,
) {
    fun turn(choice: HomeSectionChoice, on: Boolean) = save { turned(choice.section, on) }
    // It is always at the top.
    sections.find { it.section == HomeSection.SPOTLIGHT }?.let {
        ToggleLine(it.title, tr("The large pictures at the top"), it.enabled, Modifier.keepsFocus(focus, "section/${it.section}")) { on -> turn(it, on) }
        if (it.enabled) underSpotlight()
    }
    val saved = sections.filter { it.section != HomeSection.SPOTLIGHT }
    val latest by rememberUpdatedState(save)
    var rows by remember(sections) { mutableStateOf(saved) }
    var held by remember { mutableStateOf<HomeSection?>(null) }
    var dragged by remember { mutableFloatStateOf(0f) }
    fun move(section: HomeSection, by: Int): Boolean {
        val from = rows.indexOfFirst { it.section == section }
        val to = from + by
        if (from < 0 || to !in rows.indices) return false
        rows = rows.toMutableList().apply { add(to, removeAt(from)) }
        return true
    }
    fun letGo() {
        held = null
        dragged = 0f
    }
    fun drop(section: HomeSection) {
        letGo()
        val after = rows.getOrNull(rows.indexOfFirst { it.section == section } - 1)?.section
        if (rows != saved) latest { moved(section, after) }
    }
    val rowHeight = RowHeight * LocalDensity.current.fontScale.coerceAtLeast(1f)
    val height = with(LocalDensity.current) { rowHeight.toPx() }
    Box(Modifier.fillMaxWidth().height(rowHeight * rows.size)) {
        rows.forEachIndexed { at, choice ->
            key(choice.section) {
                val section = choice.section
                val here = held == section
                val place by animateFloatAsState(at * height + (if (here) dragged else 0f), if (here && !sizes.isTv) snap() else spring(), label = "place")
                Row(
                    Modifier.zIndex(if (here) 1f else 0f)
                        .offset { IntOffset(0, place.roundToInt()) }
                        .height(rowHeight).background(if (here) colors.raised else Color.Transparent, CardShape),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val handle = if (sizes.isTv) {
                        Modifier
                            .keepsFocus(focus, "move/$section")
                            .onFocusChanged { if (!it.isFocused && held == section) drop(section) }
                            .onPreviewKeyEvent {
                                val by = when (it.key) {
                                    Key.DirectionUp -> -1
                                    Key.DirectionDown -> 1
                                    else -> 0
                                }
                                if (held == section && by != 0 && it.type == KeyEventType.KeyDown) move(section, by)
                                held == section && by != 0
                            }
                            .pressable(CircleShape, { if (held == section) drop(section) else held = section })
                    } else {
                        Modifier.pointerInput(section, height, sections) {
                            detectVerticalDragGestures(
                                onDragStart = { held = section },
                                onDragEnd = { drop(section) },
                                onDragCancel = { letGo(); rows = saved },
                            ) { change, by ->
                                change.consume()
                                dragged += by
                                // Past the middle of its neighbour they change places.
                                while (dragged > height / 2 && move(section, 1)) dragged -= height
                                while (dragged < -height / 2 && move(section, -1)) dragged += height
                                val now = rows.indexOfFirst { it.section == section }
                                dragged = dragged.coerceIn(-now * height, (rows.lastIndex - now) * height)
                            }
                        }
                    }
                    Box(
                        handle.size(44.dp, rowHeight).semantics {
                            contentDescription = trf("Move {}", choice.title)
                            customActions = listOf(
                                CustomAccessibilityAction(tr("Move up")) { move(section, -1).also { drop(section) } },
                                CustomAccessibilityAction(tr("Move down")) { move(section, 1).also { drop(section) } },
                            )
                        },
                        Alignment.Center,
                    ) { Glyph(R.drawable.ic_grip, if (here) colors.accent else colors.textMuted) }
                    Box(Modifier.weight(1f)) {
                        val help = if (here && sizes.isTv) tr("Up and down move it, OK puts it down") else ""
                        ToggleLine(choice.title, help, choice.enabled, Modifier.keepsFocus(focus, "section/$section")) { turn(choice, it) }
                    }
                }
            }
        }
    }
}

@Composable
fun ToggleLine(title: String, detail: String, on: Boolean, modifier: Modifier = Modifier, onChange: (Boolean) -> Unit) = Line(
    title, detail,
    modifier.semantics {
        role = Role.Switch
        toggleableState = if (on) ToggleableState.On else ToggleableState.Off
    },
    end = {
        Box(
            Modifier.size(42.dp, 24.dp).background(if (on) colors.accent else colors.pill, CircleShape)
                .border(1.dp, if (on) Color.Transparent else colors.borderStrong, CircleShape).padding(4.dp),
            if (on) Alignment.CenterEnd else Alignment.CenterStart,
        ) { Box(Modifier.size(16.dp).background(if (on) colors.onAccent else colors.textMuted, CircleShape)) }
    },
) { onChange(!on) }

@Composable
private fun HealthDot(health: ServerHealth) = Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
    val (name, color) = when (health) {
        ServerHealth.ONLINE -> tr("Online") to colors.success
        ServerHealth.CONNECTING -> tr("Connecting") to colors.textMuted
        ServerHealth.OFFLINE -> tr("Offline") to colors.error
        ServerHealth.NEEDS_SIGN_IN -> tr("Sign in again") to colors.error
    }
    Box(Modifier.size(7.dp).background(color, CircleShape))
    Label(name, style = fonts.small, color = colors.textSecondary)
}

@Composable
private fun Appearance(app: AppModel) {
    val theme = app.theme.collectAsStateWithLifecycle().value ?: return
    Column(Modifier.padding(horizontal = 11.dp).padding(top = 10.dp, bottom = 4.dp), Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            ColorScheme.entries.forEach {
                val name = when (it) {
                    ColorScheme.SYSTEM -> tr("System")
                    ColorScheme.LIGHT -> tr("Light")
                    ColorScheme.DARK -> tr("Dark")
                }
                Chip(name, theme.scheme == it, { app.setTheme(it, theme.id) })
            }
        }
        val list = rememberLazyListState(theme.choices.indexOfFirst { it.id == theme.id }.coerceAtLeast(0))
        LazyRow(state = list, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            items(theme.choices, { it.id }) { choice ->
                val chosen = choice.id == theme.id
                Row(
                    Modifier
                        .pressable(CardShape, { app.setTheme(theme.scheme, choice.id) })
                        .padding(3.dp)
                        .background(if (chosen) colors.pill else Color.Transparent, CardShape)
                        .border(1.dp, if (chosen) colors.accent else colors.border, CardShape)
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    Row {
                        listOf(choice.dark, choice.light).forEach {
                            Box(Modifier.size(12.dp, 20.dp).background(Color(it.toInt())).border(1.dp, colors.border))
                        }
                    }
                    Label(choice.name, style = fonts.small)
                }
            }
        }
    }
}

@Composable
private fun ProfileMenu(
    core: AppCore, profile: Profile, accounts: Accounts, navigator: Navigator, onLeave: (Leave) -> Unit, onClose: () -> Unit,
) {
    val here = profile.serverId == accounts.active?.serverId && profile.userId == accounts.active?.userId
    MenuDialog(profile.name, onClose) { first ->
        if (here) {
            MenuLine(tr("Sign out"), first, R.drawable.ic_log_out) {
                onClose()
                onLeave(Leave(Leaving.SignOut, tr("Sign out?")))
            }
        } else {
            MenuLine(if (profile.signedIn) tr("Switch to this profile") else tr("Sign in"), first, R.drawable.ic_user) {
                onClose()
                if (profile.signedIn) core.act { switchProfile(profile.serverId, profile.userId) } else navigator.signIn(profile.serverId)
            }
            MenuLine(tr("Forget this profile"), icon = R.drawable.ic_trash2) {
                onClose()
                onLeave(Leave(Leaving.ForgetProfile(profile.serverId, profile.userId), trf("Forget {}?", profile.name)))
            }
        }
    }
}

/** Everything there is to change about a server. */
@Composable
private fun ServerDialog(core: AppCore, server: Server, accounts: Accounts, onLeave: (Leave) -> Unit, onLink: () -> Unit, onClose: () -> Unit) {
    var name by remember { mutableStateOf(server.name) }
    var address by remember { mutableStateOf(server.address) }
    var other by remember { mutableStateOf(server.otherAddress.orEmpty()) }
    // Which address to use: 0 for whichever answers first, then the two.
    var use by remember { mutableIntStateOf(listOf(null, server.address, server.otherAddress).indexOf(server.chosenAddress).coerceAtLeast(0)) }
    val both = listOf(address, other).map { it.trim() }
    val hasBoth = both.all { it.isNotEmpty() }
    MenuDialog(trf("Change {}", server.label), onClose, scrolls = false) { first ->
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            Column(Modifier.padding(horizontal = 12.dp), Arrangement.spacedBy(10.dp)) {
                // On a phone the keyboard would come at once and cover the rest.
                Field(tr("Name"), name, { name = it }, (if (sizes.isTv) first else Modifier).fillMaxWidth())
                Field(tr("Address"), address, { address = it }, Modifier.fillMaxWidth())
                Field(tr("Second address, for home or away"), other, { other = it }, Modifier.fillMaxWidth())
            }
            if (hasBoth) {
                Label(tr("Connect through"), Modifier.padding(start = 12.dp, top = 16.dp, bottom = 4.dp), fonts.small, colors.textMuted)
                MenuLine(tr("Either address"), detail = tr("The first that answers"), chosen = use == 0) { use = 0 }
                both.forEachIndexed { i, one ->
                    MenuLine(one, detail = if (one == server.addressInUse) tr("In use now") else null, chosen = use == i + 1) { use = i + 1 }
                }
            }
            if (!server.isPrimary) {
                Spacer(Modifier.height(8.dp))
                if (accounts.unified) {
                    val linked = accounts.profiles.find { it.serverId == server.id && it.userId == server.linkedUser }
                    MenuLine(if (linked == null) tr("Add to the Unified Library") else trf("In the Unified Library as {}", linked.name), icon = R.drawable.ic_layers) {
                        onClose()
                        onLink()
                    }
                }
                MenuLine(tr("Remove this server"), icon = R.drawable.ic_trash2) {
                    onClose()
                    onLeave(Leave(Leaving.RemoveServer(server.id), trf("Remove {}?", server.label)))
                }
            }
        }
        val main = remember { FocusRequester() }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(60.dp).downTo(main), Arrangement.End, Alignment.CenterVertically) {
            PillButton(tr("Cancel"), onClose)
            PillButton(tr("Save"), {
                onClose()
                val chosen = if (hasBoth && use > 0) both[use - 1] else null
                val named = name.trim()
                core.act {
                    // Other addresses are only saved once the server answered there.
                    if (named != server.name || both != listOf(server.address, server.otherAddress.orEmpty())) {
                        editServer(server.id, both[0], both[1], named)
                    }
                    if (chosen != server.chosenAddress) chooseAddress(server.id, chosen)
                }
            }, Modifier.focusRequester(main), filled = true, enabled = address.isNotBlank())
        }
    }
}

/** Which profile adds a server's libraries. */
@Composable
private fun LinkMenu(core: AppCore, server: Server, accounts: Accounts, navigator: Navigator, onClose: () -> Unit) =
    MenuDialog(trf("{} in the Unified Library", server.label), onClose) { first ->
        val profiles = accounts.profiles.filter { it.serverId == server.id && it.signedIn }
        profiles.forEachIndexed { i, it ->
            MenuLine(trf("As {}", it.name), if (i == 0) first else Modifier, if (it.userId == server.linkedUser) R.drawable.ic_check else R.drawable.ic_user) {
                onClose()
                core.act { linkProfile(server.id, it.userId) }
            }
        }
        MenuLine(tr("Sign in with another profile"), if (profiles.isEmpty()) first else Modifier, R.drawable.ic_plus) {
            onClose()
            navigator.signIn(server.id, link = true)
        }
        if (server.linkedUser != null) {
            MenuLine(tr("Leave it out"), icon = R.drawable.ic_x) {
                onClose()
                core.act { linkProfile(server.id, null) }
            }
        }
    }
