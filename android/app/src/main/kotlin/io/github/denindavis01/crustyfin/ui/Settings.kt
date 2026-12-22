package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.Choice
import io.github.denindavis01.crustyfin.core.ColorScheme
import io.github.denindavis01.crustyfin.core.HomeSectionChoice
import io.github.denindavis01.crustyfin.core.HomeSettings
import io.github.denindavis01.crustyfin.core.PlaybackSettings
import io.github.denindavis01.crustyfin.core.Profile
import io.github.denindavis01.crustyfin.core.Server
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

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
    var choosing by remember { mutableStateOf<Setting?>(null) }
    fun save(next: HomeSettings) {
        home = next
        core.act { setHomeSettings(next) }
    }
    /** One of the settings with a few options, by the [id] that keeps the focus. */
    fun LazyListScope.setting(id: String, name: String, choice: Choice, choose: (UInt) -> Unit) = item(id) {
        Line(name, choice.name(), Modifier.keepsFocus(focus, id)) { choosing = Setting(name, choice, choose) }
    }

    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 680.dp).fillMaxSize(),
            contentPadding = PaddingValues(horizontal = if (sizes.isTv) 24.dp else 8.dp, vertical = sizes.topMargin),
        ) {
            item { Label(tr("Settings"), Modifier.statusBarsPadding().padding(horizontal = 14.dp), fonts.title) }

            heading(tr("Profiles"))
            items(accounts.profiles, { "profile/${it.serverId}/${it.userId}" }) {
                val here = it.serverId == accounts.active?.serverId && it.userId == accounts.active?.userId
                val on = accounts.servers.find { s -> s.id == it.serverId }?.label.orEmpty()
                val detail = when {
                    here -> "$on • ${tr("Signed in")}"
                    it.signedIn -> on
                    else -> "$on • ${tr("Needs its password")}"
                }
                Line(it.name, detail, Modifier.keepsFocus(focus, "profile/${it.serverId}/${it.userId}", here), R.drawable.ic_user) { profile = it }
            }
            item { Line(tr("Add a profile"), tr("Switch between people or servers"), Modifier.keepsFocus(focus, "add"), R.drawable.ic_plus) { navigator.signIn() } }

            heading(tr("Servers"))
            items(accounts.servers, { "server/${it.id}" }) {
                Line(
                    it.label, it.address, Modifier.keepsFocus(focus, "server/${it.id}"), R.drawable.ic_server,
                    end = { it.health?.let { health -> HealthDot(health) } },
                ) { server = it }
            }
            item {
                Line(tr("Add a server"), tr("Shows its libraries together with yours"), Modifier.keepsFocus(focus, "add-server"), R.drawable.ic_plus) {
                    navigator.signIn(link = true)
                }
            }

            if (accounts.servers.size > 1) {
                heading(tr("Unified Library"))
                toggle(tr("Show all servers together"), tr("One library with every server's titles"), accounts.unified, focus, "unified") {
                    core.act { setUnifiedLibrary(it) }
                }
                if (accounts.unified) {
                    toggle(tr("Copy watched marks"), tr("A title counts as watched on every server that has it"), accounts.syncWatched, focus, "sync-watched") {
                        core.act { setSync(it, accounts.syncFavorites) }
                    }
                    toggle(tr("Copy favorites"), tr("Favorites are the same on every server"), accounts.syncFavorites, focus, "sync-favorites") {
                        core.act { setSync(accounts.syncWatched, it) }
                    }
                    toggle(
                        tr("Combine libraries of a kind"), tr("One Movies and one Shows library, whatever their names"),
                        accounts.combineByKind, focus, "same-kind",
                    ) { core.act { setCombining(it, accounts.bestCopyOnly) } }
                    toggle(
                        tr("Best quality only"), tr("Only the sharpest copy is offered, then the highest bitrate"),
                        accounts.bestCopyOnly, focus, "best-only",
                    ) { core.act { setCombining(accounts.combineByKind, it) } }
                }
            }

            playback?.let { now ->
                fun save(next: PlaybackSettings) {
                    playback = next
                    core.act { setPlaybackSettings(next) }
                }
                fun playback(id: String, name: String, choice: Choice, change: PlaybackSettings.(Choice) -> PlaybackSettings) =
                    setting(id, name, choice) { save(now.change(choice.copy(chosen = it))) }
                heading(tr("Playback"))
                playback("audio-language", tr("Sound language"), now.audioLanguage) { copy(audioLanguage = it) }
                playback("subtitles", tr("Subtitles"), now.subtitleMode) { copy(subtitleMode = it) }
                playback("subtitle-language", tr("Subtitle language"), now.subtitleLanguage) { copy(subtitleLanguage = it) }
                toggle(tr("Skip intros"), tr("Without asking, where the server knows them"), now.skipIntros, focus, "skip-intros") {
                    save(now.copy(skipIntros = it))
                }
                toggle(tr("Play the next episode"), tr("By itself when one ends"), now.playNext, focus, "play-next") { save(now.copy(playNext = it)) }
                heading(tr("How subtitles look"))
                playback("subtitle-size", tr("Size"), now.subtitleSize) { copy(subtitleSize = it) }
                playback("subtitle-background", tr("Behind the text"), now.subtitleBackground) { copy(subtitleBackground = it) }
                playback("subtitle-color", tr("Color"), now.subtitleColor) { copy(subtitleColor = it) }
            }

            heading(tr("Appearance"))
            item { Appearance(app) }
            language?.let { now ->
                val codes = listOf(null) + now.choices.map { it.code }
                val names = listOf(tr("Same as this device")) + now.choices.map { it.name }
                setting("language", tr("Language"), Choice(names, codes.indexOf(now.chosen).coerceAtLeast(0).toUInt())) {
                    app.setLanguage(codes[it.toInt()])
                }
            }

            heading(tr("Home"))
            home?.let { now ->
                val percent = now.cardPercent.toInt()
                val percents = (CardSizes + percent).distinct().sorted()
                setting("card-size", tr("Card size"), Choice(percents.map { "$it%" }, percents.indexOf(percent).toUInt())) {
                    save(now.copy(cardPercent = percents[it.toInt()].toUInt()))
                }
            }
            val sections = home?.sections.orEmpty()
            fun save(next: List<HomeSectionChoice>) = home?.let { save(it.copy(sections = next)) }
            items(sections, { "section/${it.section}" }) { choice ->
                val at = sections.indexOf(choice)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        ToggleLine(choice.title, "", choice.enabled, Modifier.keepsFocus(focus, "section/${choice.section}")) { on ->
                            save(sections.map { if (it.section == choice.section) it.copy(enabled = on) else it })
                        }
                    }
                    if (at > 0) {
                        RoundButton(R.drawable.ic_chevron_up, trf("Move {} up", choice.title), {
                            save(sections.toMutableList().apply { add(at - 1, removeAt(at)) })
                        })
                    }
                }
            }

            heading(tr("About"))
            item { Line("CrustyFin ${BuildConfig.VERSION_NAME}", tr("A Jellyfin client"), Modifier.keepsFocus(focus, "about"), R.drawable.ic_info) {} }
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

/** How big Home's cards can be, in percent. */
private val CardSizes = 50..130 step 10

/** One of the settings with a few options. */
private class Setting(val name: String, val choice: Choice, val choose: (UInt) -> Unit)

private fun Choice.name() = options.getOrNull(chosen.toInt()).orEmpty()

private fun LazyListScope.heading(text: String) = item {
    Label(text, Modifier.padding(start = 14.dp, top = 26.dp, bottom = 6.dp), fonts.label, colors.textMuted)
}

private fun LazyListScope.toggle(title: String, detail: String, on: Boolean, focus: FocusKeeper, id: String, onChange: (Boolean) -> Unit) =
    item(id) { ToggleLine(title, detail, on, Modifier.keepsFocus(focus, id), onChange) }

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
    Column(Modifier.padding(horizontal = 11.dp), Arrangement.spacedBy(10.dp)) {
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
        LazyRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            items(theme.choices, { it.id }) { choice ->
                val chosen = choice.id == theme.id
                Row(
                    Modifier
                        .pressable(CardShape, { app.setTheme(theme.scheme, choice.id) })
                        .padding(3.dp)
                        .background(if (chosen) colors.pill else Color.Transparent, CardShape)
                        .border(1.dp, if (chosen) colors.borderStrong else colors.border, CardShape)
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
