package io.github.denindavis01.crustyfin

import android.app.Activity
import android.app.Application
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import io.github.denindavis01.crustyfin.core.CoreConfig
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.CrustyCore
import io.github.denindavis01.crustyfin.core.CrustyCoreInterface
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.PlayerActivity
import io.github.denindavis01.crustyfin.player.PlayerModel
import io.github.denindavis01.crustyfin.player.adjustableSound
import java.util.Locale
import java.util.UUID
import kotlin.random.Random
import kotlin.random.nextULong
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.launch

/** Gives the certificate checker its Android context. Must run before the core opens. */
object NativeInit {
    init {
        System.loadLibrary("crustyfin_ffi")
    }

    @JvmStatic
    external fun initVerifier(context: Context)
}

class CrustyApp : Application(), SingletonImageLoader.Factory {
    lateinit var graph: Graph
        private set

    override fun onCreate() {
        super.onCreate()
        NativeInit.initVerifier(this)
        graph = Graph(this)
        registerActivityLifecycleCallbacks(OnScreen { graph.showing(it) })
    }

    override fun newImageLoader(context: PlatformContext): ImageLoader = imageLoader(context, graph.http)
}

/** Notices when the app comes on screen and leaves it. One of its activities may cover another. */
private class OnScreen(private val changed: (Boolean) -> Unit) : Application.ActivityLifecycleCallbacks {
    private var started = 0

    override fun onActivityStarted(activity: Activity) {
        if (started++ == 0) changed(true)
    }

    override fun onActivityStopped(activity: Activity) {
        if (--started == 0) changed(false)
    }

    override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
    override fun onActivityDestroyed(activity: Activity) = Unit
}

/** What lives as long as the app does. */
@OptIn(ExperimentalCoroutinesApi::class)
class Graph(app: Application) : Stage {
    /** For work that should finish even when its screen is closed. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val events = AppEvents()
    val isTv = app.isTv()

    /** Opening reads the disk, so it happens in the background. */
    val core: Deferred<CrustyCoreInterface> = scope.async(Dispatchers.IO) {
        CrustyCore.open(app.coreConfig(isTv), DeviceKeys(), events)
    }

    val keeper = keeper(app)

    /** The core as all screens use it. */
    val app: Deferred<AppCore> = scope.async { AppCore(core.await(), events, scope, net = watchNetwork(app), keeper = keeper, places = app::downloadPlaces) }

    override var order: PlayOrder? = null

    /** The last player opened. It may still play in its small window when another title is chosen. */
    override var player: PlayerModel? = null

    val context: Context = app
    private var onScreen = false

    override fun open(order: PlayOrder) = PlayerActivity.start(context, order)

    init {
        if (isTv) scope.launch {
            // An order may open the player, which needs it. When it doesn't open, the page says so.
            runCatching { this@Graph.app.await() }.getOrNull() ?: return@launch
            val controlled = Controlled(this@Graph)
            core.await().run {
                // The system may have started the app for something else, without a screen.
                setForeground(onScreen)
                startRemote(volume = context.adjustableSound() != null, controlled)
            }
            controlled.run()
        }
        scope.launch {
            val app = runCatching { this@Graph.app.await() }.getOrNull() ?: return@launch
            // The system may have started the app for its downloads, without a screen.
            core.await().setForeground(onScreen)
            app.downloads.run()
        }
        // What still plays belongs to the profile that was signed in, and would go on with the new one's sign-in.
        scope.launch {
            events.changes.collect {
                if (it != CoreEvent.AccountChanged && it != CoreEvent.SessionExpired) return@collect
                player?.close()
                // The devices are that account's.
                this@Graph.app.await().devices.forget()
            }
        }
    }

    val http = httpClient { if (core.isCompleted && !core.isCancelled) core.getCompleted() else null }

    fun showing(onScreen: Boolean) {
        this.onScreen = onScreen
        scope.launch {
            runCatching { core.await() }.onSuccess { it.setForeground(onScreen) }
            val app = runCatching { app.await() }.getOrNull() ?: return@launch
            app.downloads.onScreen.value = this@Graph.onScreen
            if (onScreen) app.updates.appOpened()
        }
    }
}

private fun Context.coreConfig(isTv: Boolean) = CoreConfig(
    dataDir = noBackupFilesDir.resolve("core").path,
    appVersion = BuildConfig.VERSION_NAME,
    deviceName = deviceName(),
    isTv = isTv,
    language = Locale.getDefault().language,
    installSeed = UUID.randomUUID().toString(),
    launchSeed = Random.nextULong(),
    allowedHosts = BuildConfig.TEST_SERVERS.takeIf { it.isNotEmpty() }?.split(","),
    apk = apkKind(BuildConfig.VERSION_CODE),
    updateDir = cacheDir.resolve("updates").path,
    downloadsDir = (getExternalFilesDir("downloads") ?: filesDir.resolve("downloads")).path,
    testReleases = BuildConfig.TEST_RELEASES.ifEmpty { null },
    verboseLog = BuildConfig.DEBUG,
)

/** What the server's device list shows: the maker and model, without saying the maker twice. */
private fun deviceName(): String {
    val maker = Build.MANUFACTURER.orEmpty().trim()
    val model = Build.MODEL.orEmpty().trim()
    val name = if (model.startsWith(maker, ignoreCase = true)) model else "$maker $model"
    return name.replaceFirstChar(Char::uppercase).ifBlank { "Android" }
}

private fun Context.isTv(): Boolean {
    val mode = getSystemService(UiModeManager::class.java)?.currentModeType
    return mode == Configuration.UI_MODE_TYPE_TELEVISION ||
        packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
}
