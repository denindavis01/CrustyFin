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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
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
import io.github.denindavis01.crustyfin.core.HomeSettings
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
    var editing by remember { mutableStateOf<Server?>(null) }
    var linking by remember { mutableStateOf<Server?>(null) }
    val language by app.language.collectAsStateWithLifecycle()
    var home by remember { mutableStateOf<HomeSettings?>(null) }
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    // Their names are in the app's language too.
    LaunchedEffect(language) {
        core.events.attempt {
            home = core.ask { homeSettings() }
            playback = core.ask { playbackSettings() }
        }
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
    var choosing by remember { mutableStateOf<Setting?>(null) }
    fun save(next: HomeSettings) {
        home = next
        core.act { setHomeSettings(next) }
    }
    /** One of the settings with a few options, by the [id] that keeps the focus. */
    @Composable
    fun Setting(id: String, name: String, choice: Choice, choose: (UInt) -> Unit) =
        Line(name, choice.name(), Modifier.keepsFocus(focus, id)) { choosing = Setting(name, choice, choose) }

    @Composable
    fun Toggle(title: String, detail: String, on: Boolean, id: String, onChange: (Boolean) -> Unit) =
        ToggleLine(title, detail, on, Modifier.keepsFocus(focus, id), onChange)

    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 680.dp).fillMaxSize(),
            contentPadding = PaddingValues(horizontal = if (sizes.isTv) 24.dp else 12.dp, vertical = sizes.topMargin),
        ) {
            item { Label(tr("Settings"), Modifier.statusBarsPadding().padding(horizontal = 14.dp), fonts.title) }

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
                        Line(
                            it.label, it.address, Modifier.keepsFocus(focus, "server/${it.id}"), R.drawable.ic_server,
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
                    Setting("audio-language", tr("Sound language"), now.audioLanguage) { save(now.copy(audioLanguage = now.audioLanguage.copy(chosen = it))) }
                    Setting("subtitles", tr("Subtitles"), now.subtitleMode) { save(now.copy(subtitleMode = now.subtitleMode.copy(chosen = it))) }
                    Setting("subtitle-language", tr("Subtitle language"), now.subtitleLanguage) {
                        save(now.copy(subtitleLanguage = now.subtitleLanguage.copy(chosen = it)))
                    }
                    Toggle(tr("Skip intros"), tr("Without asking, where they are known"), now.skipIntros, "skip-intros") { save(now.copy(skipIntros = it)) }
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
                panel(tr("How subtitles look")) {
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
                    val percent = now.cardPercent.toInt()
                    val percents = (CardSizes + percent).distinct().sorted()
                    Setting("card-size", tr("Card size"), Choice(percents.map { "$it%" }, percents.indexOf(percent).toUInt())) {
                        save(now.copy(cardPercent = percents[it.toInt()].toUInt()))
                    }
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
                panel(tr("Home")) { HomeRows(now.sections, focus) { save(now.copy(sections = it)) } }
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
    profile?.let { ProfileMenu(core, it, accounts, navigator) { profile = null } }
    server?.let { chosen ->
        ServerMenu(core, chosen, accounts, { server = null }, onEdit = { editing = chosen }, onLink = { linking = chosen })
    }
    editing?.let { EditServer(core, it) { editing = null } }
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

/** One of the settings with a few options. */
private class Setting(val name: String, val choice: Choice, val choose: (UInt) -> Unit)

private fun Choice.name() = options.getOrNull(chosen.toInt()).orEmpty()

/** What belongs together, under its name. */
private fun LazyListScope.panel(name: String, lines: @Composable ColumnScope.() -> Unit) = item(name) {
    Label(name, Modifier.padding(start = 14.dp, top = 22.dp, bottom = 8.dp), fonts.label, colors.textMuted)
    Column(
        Modifier.fillMaxWidth().background(colors.surface, PanelShape).border(1.dp, colors.border, PanelShape).padding(4.dp),
        content = lines,
    )
}

private val PanelShape = RoundedCornerShape(16.dp)
private val RowHeight = 58.dp

/** Which rows Home has, and their order. A finger drags a row by its handle; a remote picks it up there, moves it and puts it down. */
@Composable
private fun HomeRows(sections: List<HomeSectionChoice>, focus: FocusKeeper, save: (List<HomeSectionChoice>) -> Unit) {
    fun turn(choice: HomeSectionChoice, on: Boolean) = save(sections.map { if (it.section == choice.section) it.copy(enabled = on) else it })
    // It is always at the top.
    sections.find { it.section == HomeSection.SPOTLIGHT }?.let {
        ToggleLine(it.title, tr("The large pictures at the top"), it.enabled, Modifier.keepsFocus(focus, "section/${it.section}")) { on -> turn(it, on) }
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
    fun drop() {
        letGo()
        val moved = rows.iterator()
        if (rows != saved) latest(sections.map { if (it.section == HomeSection.SPOTLIGHT) it else moved.next() })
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
                            .onFocusChanged { if (!it.isFocused && held == section) drop() }
                            .onPreviewKeyEvent {
                                val by = when (it.key) {
                                    Key.DirectionUp -> -1
                                    Key.DirectionDown -> 1
                                    else -> 0
                                }
                                if (held == section && by != 0 && it.type == KeyEventType.KeyDown) move(section, by)
                                held == section && by != 0
                            }
                            .pressable(CircleShape, { if (held == section) drop() else held = section })
                    } else {
                        Modifier.pointerInput(section, height, sections) {
                            detectVerticalDragGestures(
                                onDragStart = { held = section },
                                onDragEnd = ::drop,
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
                                CustomAccessibilityAction(tr("Move up")) { move(section, -1).also { drop() } },
                                CustomAccessibilityAction(tr("Move down")) { move(section, 1).also { drop() } },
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
private fun ToggleLine(title: String, detail: String, on: Boolean, modifier: Modifier = Modifier, onChange: (Boolean) -> Unit) = Line(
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
private fun ProfileMenu(core: AppCore, profile: Profile, accounts: Accounts, navigator: Navigator, onClose: () -> Unit) {
    val here = profile.serverId == accounts.active?.serverId && profile.userId == accounts.active?.userId
    MenuDialog(profile.name, onClose) { first ->
        if (here) {
            MenuLine(tr("Sign out"), first, R.drawable.ic_log_out) {
                onClose()
                core.act { signOut() }
            }
        } else {
            MenuLine(if (profile.signedIn) tr("Switch to this profile") else tr("Sign in"), first, R.drawable.ic_user) {
                onClose()
                if (profile.signedIn) core.act { switchProfile(profile.serverId, profile.userId) } else navigator.signIn(profile.serverId)
            }
            MenuLine(tr("Forget this profile"), icon = R.drawable.ic_trash2) {
                onClose()
                core.act { forgetProfile(profile.serverId, profile.userId) }
            }
        }
    }
}

@Composable
private fun ServerMenu(
    core: AppCore, server: Server, accounts: Accounts,
    onClose: () -> Unit, onEdit: () -> Unit, onLink: () -> Unit,
) = MenuDialog(server.label, onClose) { first ->
    MenuLine(tr("Change its addresses or name"), first, R.drawable.ic_settings) {
        onClose()
        onEdit()
    }
    if (accounts.unified && !server.isPrimary) {
        val linked = accounts.profiles.find { it.serverId == server.id && it.userId == server.linkedUser }
        MenuLine(if (linked == null) tr("Add to the Unified Library") else trf("In the Unified Library as {}", linked.name), icon = R.drawable.ic_layers) {
            onClose()
            onLink()
        }
    }
    if (!server.isPrimary) {
        MenuLine(tr("Remove this server"), icon = R.drawable.ic_trash2) {
            onClose()
            core.act { removeServer(server.id) }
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

@Composable
private fun EditServer(core: AppCore, server: Server, onClose: () -> Unit) {
    var name by remember { mutableStateOf(server.name) }
    var address by remember { mutableStateOf(server.address) }
    var other by remember { mutableStateOf(server.otherAddress.orEmpty()) }
    MenuDialog(trf("Change {}", server.label), onClose) { first ->
        Column(Modifier.padding(horizontal = 12.dp), Arrangement.spacedBy(10.dp)) {
            Field(tr("Name"), name, { name = it }, first.fillMaxWidth())
            Field(tr("Address"), address, { address = it }, Modifier.fillMaxWidth())
            Field(tr("Second address, for home or away"), other, { other = it }, Modifier.fillMaxWidth())
            val main = remember { FocusRequester() }
            Row(Modifier.fillMaxWidth().height(60.dp).downTo(main), Arrangement.End, Alignment.CenterVertically) {
                PillButton(tr("Cancel"), onClose)
                PillButton(tr("Save"), {
                    onClose()
                    core.act {
                        editServer(server.id, address.trim(), other.trim(), name.trim())
                    }
                }, Modifier.focusRequester(main), filled = true, enabled = address.isNotBlank())
            }
        }
    }
}
