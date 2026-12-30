package io.github.denindavis01.crustyfin.ui

import android.graphics.Color.TRANSPARENT
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.LocalActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.core.Language
import io.github.denindavis01.crustyfin.Graph
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.ColorScheme
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.HomeSettings
import io.github.denindavis01.crustyfin.core.MediaLibrary
import io.github.denindavis01.crustyfin.core.Theme
import io.github.denindavis01.crustyfin.core.ThemeColors
import io.github.denindavis01.crustyfin.forPeople
import io.github.denindavis01.crustyfin.player.PlayerActivity
import io.github.denindavis01.crustyfin.Texts
import io.github.denindavis01.crustyfin.tr
import java.util.Locale
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** The default theme, until the saved one is read. */
internal val StartColors = ThemeColors(
    isLight = false, canvas = 0xFF0D0D0Fu, surface = 0xFF17171Au, recessed = 0xFF121215u, raised = 0xFF1E1E21u,
    placeholder = 0xFF1D1D20u, accent = 0xFFFFFFFFu, onAccent = 0xFF000000u, text = 0xFFFFFFFFu,
    textSecondary = 0xBDFFFFFFu, textMuted = 0x85FFFFFFu, textFaint = 0x38FFFFFFu, border = 0x1AFFFFFFu,
    borderStrong = 0x40FFFFFFu, pill = 0x0DFFFFFFu, error = 0xFFF87171u, success = 0xFF34D399u,
)

/** Who is signed in, which libraries there are, and how the app looks. */
class AppModel(val core: AppCore) : ViewModel() {
    private val accountsNow = MutableStateFlow<Accounts?>(null)
    val accounts = accountsNow.asStateFlow()
    private val librariesNow = MutableStateFlow(emptyList<MediaLibrary>())
    val libraries = librariesNow.asStateFlow()
    private val themeNow = MutableStateFlow<Theme?>(null)
    val theme = themeNow.asStateFlow()
    val messagePlace = MessagePlace()
    private var systemIsLight = false

    /** It is settled which screen the app opened with. */
    var isPlaced = false
    private val languageNow = MutableStateFlow<Language?>(null)
    val language = languageNow.asStateFlow()
    private val homeNow = MutableStateFlow<HomeSettings?>(null)

    /** How the signed-in profile wants Home, with the size of cards everywhere. */
    val home = homeNow.asStateFlow()

    /** The latest change to [home], which may still be being saved. */
    private var homeSave: Job? = null
    private val homeReads = Mutex()

    init {
        val events = core.events
        viewModelScope.launch {
            events.keepLoaded({ it != CoreEvent.LibraryChanged && it !is CoreEvent.ItemChanged }) {
                events.attempt { accountsNow.value = core.ask { accounts() } }
            }
        }
        viewModelScope.launch {
            events.keepLoaded({ it == CoreEvent.LibraryChanged || it == CoreEvent.AccountChanged }) {
                loadHome()
                events.attempt { librariesNow.value = core.ask { libraries() } }
            }
        }
    }

    /** Reads [home] again. A change made meanwhile stays on screen until it is saved. */
    suspend fun loadHome() {
        while (true) {
            val save = homeSave
            val saving = save?.isActive == true
            // One at a time, so that an older answer never comes last.
            homeReads.withLock {
                var read: HomeSettings? = null
                core.events.attempt { read = core.ask { homeSettings() } }
                val now = read ?: return
                // What another profile changed is not for this one, nor worth waiting for.
                val another = now.profile != homeNow.value?.profile
                if (another) homeSave = null
                if (another || !saving && homeSave === save) {
                    homeNow.value = now
                    return
                }
            }
            homeSave?.join()
        }
    }

    fun changeHome(change: HomeSettings.() -> HomeSettings) {
        val old = homeNow.value ?: return
        homeNow.value = old.change()
        val before = homeSave
        homeSave = core.outlasting {
            before?.join()
            val worked = core.events.attempt {
                core.ask {
                    // Made to what is saved, so that a change that failed before isn't saved with this one.
                    val saved = homeSettings()
                    if (saved.profile != old.profile) return@ask
                    val new = saved.change()
                    // The core leaves libraries that aren't sent as they are, and another profile's settings.
                    setHomeSettings(
                        new.copy(
                            profile = old.profile,
                            libraries = new.libraries - saved.libraries.toSet(),
                            recentLibraries = new.recentLibraries - saved.recentLibraries.toSet(),
                        ),
                    )
                }
            }
            if (!worked) viewModelScope.launch { loadHome() }
        }
    }

    fun loadTheme(systemIsLight: Boolean) {
        this.systemIsLight = systemIsLight
        viewModelScope.launch { core.events.attempt { themeNow.value = core.ask { theme(systemIsLight) } } }
    }

    /** Takes the language chosen here, or the device's. */
    fun loadLanguage() {
        viewModelScope.launch { core.events.attempt { showLanguage() } }
    }

    private suspend fun showLanguage() {
        val language = core.ask { language(Locale.getDefault().language) }
        Texts.inUse = language.texts
        languageNow.value = language
    }

    fun setLanguage(code: String?) {
        viewModelScope.launch {
            core.events.attempt {
                core.ask { setLanguage(code) }
                showLanguage()
            }
        }
    }

    fun setTheme(scheme: ColorScheme, id: String) {
        viewModelScope.launch {
            core.events.attempt {
                themeNow.value = core.ask {
                    setTheme(scheme, id)
                    theme(systemIsLight)
                }
            }
        }
    }
}

@Composable
fun AppRoot(graph: Graph) {
    val opened by produceState<Result<AppCore>?>(null) {
        value = runCatching { graph.app.await() }
    }
    val core = opened?.getOrNull()
    if (core == null) {
        Look(remember { Palette(StartColors) }, graph.isTv) {
            Box(Modifier.fillMaxSize().background(colors.canvas)) {
                opened?.exceptionOrNull()?.let { Notice(tr("CrustyFin couldn't start"), it.forPeople()) }
            }
        }
        return
    }
    val app = viewModel { AppModel(core) }
    val systemIsLight = !isSystemInDarkTheme()
    LaunchedEffect(systemIsLight) { app.loadTheme(systemIsLight) }
    // The device's language can only change with a new activity.
    LaunchedEffect(Unit) { app.loadLanguage() }
    val language by app.language.collectAsStateWithLifecycle()
    val theme by app.theme.collectAsStateWithLifecycle()
    val palette = remember(theme) { Palette(theme?.colors ?: StartColors) }
    val activity = LocalActivity.current as? ComponentActivity
    // After a rotation the library goes back to the style MainActivity started with, which follows
    // the system's theme and not the app's.
    LaunchedEffect(palette.isLight, LocalConfiguration.current) {
        val bars = if (palette.isLight) SystemBarStyle.light(TRANSPARENT, TRANSPARENT) else SystemBarStyle.dark(TRANSPARENT)
        activity?.enableEdgeToEdge(bars, bars)
    }
    val accounts by app.accounts.collectAsStateWithLifecycle()
    val home by app.home.collectAsStateWithLifecycle()
    val context = LocalContext.current
    fun UInt?.share() = (this ?: 100u).toFloat() / 100
    Look(palette, graph.isTv, home?.cardPercent.share(), home?.spotlightPercent.share()) {
        Box(Modifier.fillMaxSize().background(colors.canvas)) {
            val now = accounts
            val active = now?.active
            val kept by core.downloads.list.collectAsStateWithLifecycle()
            // What is on this device needs no server, so not its sign-in either.
            var withoutSignIn by rememberSaveable { mutableStateOf(false) }
            LaunchedEffect(now?.expired) { if (now?.expired == false) withoutSignIn = false }
            when {
                now == null || language == null || home == null -> {}
                active == null || now.expired && !withoutSignIn -> {
                    val hasSome = active != null && kept.orEmpty().any { it.state == DownloadState.DONE }
                    val toDownloads = {
                        app.isPlaced = false
                        withoutSignIn = true
                    }
                    SignInScreen(core, now, expired = active.takeIf { now.expired }, onDownloads = toDownloads.takeIf { hasSome })
                }
                // Another profile starts over at its own Home.
                else -> key(active.serverId, active.userId) {
                    val signIn = { withoutSignIn = false }
                    Main(app, now, signIn.takeIf { now.expired }) { PlayerActivity.start(context, it) }
                }
            }
            Messages(core, app.messagePlace)
            if (core.updates.open) UpdateCard(core.updates)
        }
    }
}
