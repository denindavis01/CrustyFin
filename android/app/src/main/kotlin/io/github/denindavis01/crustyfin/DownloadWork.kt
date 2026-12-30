package io.github.denindavis01.crustyfin

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.os.PersistableBundle
import android.os.PowerManager
import android.text.format.Formatter
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import java.util.Locale
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch

/*
 * Downloads go on while the app isn't on screen. Android 14 has jobs for that, which it starts and stops with the
 * network. Before, there is only a service with a notification, which newer versions stop after some hours.
 */

private const val JOB = 1
private const val NOTICE = 1
private const val CHANNEL = "downloads"
private const val METERED = "metered"
private const val TURN = "turn"

/** The system doesn't start a job whose bytes wouldn't all arrive in time, unless it can be done in pieces like this. */
private const val PIECE = 16L * 1024 * 1024

fun keeper(context: Context): Keeper =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) JobKeeper(context) else ServiceKeeper(context)

/** Follows which network is in use. A server at home needs no internet, so whether there is any doesn't matter. */
fun watchNetwork(context: Context): StateFlow<Net> {
    val now = MutableStateFlow(Net.NONE)
    val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            now.value = if (capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)) Net.FREE else Net.METERED
        }

        override fun onLost(network: Network) {
            now.value = Net.NONE
        }
    }
    context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(callback)
    return now
}

@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class JobKeeper(private val context: Context) : Keeper {
    override val permit = MutableStateFlow<Permit?>(null)
    private val scheduler = context.getSystemService(JobScheduler::class.java)

    /** The job that runs. The system wants its parameters kept until it is finished. */
    private var running: Pair<DownloadJob, JobParameters>? = null

    override fun ask(metered: Boolean, bytes: Long?) {
        // The usual ways to ask for a network want one with internet.
        val network = NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        if (!metered) network.addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
        val job = JobInfo.Builder(JOB, ComponentName(context, DownloadJob::class.java))
            .setUserInitiated(true)
            .setRequiredNetwork(network.build())
            .setEstimatedNetworkBytes(bytes ?: JobInfo.NETWORK_BYTES_UNKNOWN.toLong(), JobInfo.NETWORK_BYTES_UNKNOWN.toLong())
            .setExtras(PersistableBundle().apply {
                putBoolean(METERED, metered)
                putLong(TURN, System.nanoTime())
            })
        if (bytes != null && bytes >= PIECE) job.setMinimumNetworkChunkBytes(PIECE)
        // It takes the place of the one that runs, if any.
        if (scheduler.schedule(job.build()) != JobScheduler.RESULT_SUCCESS) Log.w("crustyfin", "The system takes no job for downloads now")
    }

    override fun rest() = finish(again = true)

    override fun callOff() {
        finish(again = false)
        scheduler.cancel(JOB)
    }

    private fun finish(again: Boolean) {
        val (job, params) = running ?: return
        job.jobFinished(params, again)
        ended(job, params)
    }

    fun started(job: DownloadJob, params: JobParameters) {
        running = job to params
        permit.value = Permit(params.extras.getBoolean(METERED))
    }

    fun ended(job: DownloadJob, params: JobParameters) {
        val now = running
        // The system can say so of a job after another one took its place. Its parameters are a copy then.
        if (now != null && now.second.extras.getLong(TURN) != params.extras.getLong(TURN)) {
            if (now.first !== job) job.quiet()
            return
        }
        job.quiet()
        running = null
        permit.value = null
    }
}

/** Lets downloads run from Android 14 on. */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
class DownloadJob : JobService() {
    private var telling: Job? = null
    private val graph get() = (application as CrustyApp).graph
    private val keeper get() = graph.keeper as JobKeeper

    override fun onStartJob(params: JobParameters): Boolean {
        fun show(notice: Notice?) = setNotification(params, NOTICE, notification(notice), JOB_END_NOTIFICATION_POLICY_REMOVE)
        // The system waits only a few seconds for it.
        show(null)
        quiet()
        telling = graph.tell(::show)
        keeper.started(this, params)
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        Log.i("crustyfin", "The system stops the downloads: ${params.stopReason}")
        keeper.ended(this, params)
        return params.stopReason != JobParameters.STOP_REASON_CANCELLED_BY_APP
    }

    fun quiet() {
        telling?.cancel()
        telling = null
    }
}

class ServiceKeeper(private val context: Context) : Keeper {
    override val permit = MutableStateFlow<Permit?>(null)
    private val service = Intent(context, DownloadService::class.java)

    override fun ask(metered: Boolean, bytes: Long?) {
        try {
            context.startService(service.putExtra(METERED, metered))
        } catch (e: IllegalStateException) {
            // The app left the screen just now.
            Log.w("crustyfin", "The system takes no service for downloads now", e)
        }
    }

    // Once stopped it couldn't come back by itself, and while it waits it costs next to nothing.
    override fun rest() = Unit

    override fun callOff() {
        context.stopService(service)
    }
}

/** Lets downloads run before Android 14. */
class DownloadService : Service() {
    private var telling: Job? = null
    private val graph get() = (application as CrustyApp).graph
    private val keeper get() = graph.keeper as ServiceKeeper
    private val awake by lazy {
        val power = getSystemService(PowerManager::class.java)
        power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "crustyfin:downloads").apply { setReferenceCounted(false) }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        try {
            ServiceCompat.startForeground(this, NOTICE, notification(null), type)
        } catch (e: IllegalStateException) {
            Log.w("crustyfin", "The system lets no downloads run now", e)
            stopSelf()
            return START_NOT_STICKY
        }
        val notices = getSystemService(NotificationManager::class.java)
        telling?.cancel()
        telling = graph.tell { notice ->
            notices.notify(NOTICE, notification(notice))
            // Each piece of news keeps the processor on for a while. When nothing moves it may sleep.
            if (notice.moves) awake.acquire(5.minutes.inWholeMilliseconds) else if (awake.isHeld) awake.release()
        }
        keeper.permit.value = Permit(intent?.getBooleanExtra(METERED, false) == true)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        telling?.cancel()
        if (awake.isHeld) awake.release()
        keeper.permit.value = null
    }
}

/** The buttons of the notification. */
class DownloadButtons : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val graph = (context.applicationContext as CrustyApp).graph
        val done = goAsync()
        graph.scope.launch {
            try {
                val downloads = graph.app.await().downloads
                when (intent.action) {
                    PAUSE -> downloads.pauseAll().join()
                    CANCEL -> intent.getStringExtra(CANCEL)?.let { downloads.remove(it).join() }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("crustyfin", "A button for downloads did nothing", e)
            } finally {
                done.finish()
            }
        }
    }

    companion object {
        const val PAUSE = "io.github.denindavis01.crustyfin.PAUSE_DOWNLOADS"
        const val CANCEL = "io.github.denindavis01.crustyfin.CANCEL_DOWNLOAD"
    }
}

/** Gives [show] what the notification is to say, at most once a second. */
private fun Graph.tell(show: (Notice) -> Unit): Job = scope.launch {
    val app = try {
        app.await()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.e("crustyfin", "No downloads without the core", e)
        return@launch keeper.callOff()
    }
    app.loadTexts()
    app.downloads.notices { Formatter.formatShortFileSize(context, it) }.conflate().collect {
        show(it)
        delay(1.seconds)
    }
}

/** The system may have started the app for its downloads alone. Otherwise a screen has done this. */
private suspend fun AppCore.loadTexts() {
    if (Texts.inUse.isEmpty()) events.attempt { Texts.inUse = ask { language(Locale.getDefault().language) }.texts }
}

private fun Context.notification(notice: Notice?): Notification {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        // Made again, it only takes the name in today's language.
        val channel = NotificationChannel(CHANNEL, tr("Downloads"), NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }
    val open = Intent(this, MainActivity::class.java).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val lasting = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    fun button(action: String, id: String? = null) =
        PendingIntent.getBroadcast(this, 0, Intent(this, DownloadButtons::class.java).setAction(action).putExtra(DownloadButtons.CANCEL, id), lasting)
    val shown = NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_cloud_download)
        .setContentTitle(notice?.title ?: tr("Downloads"))
        .setContentText(notice?.text ?: tr("Getting ready"))
        .setContentIntent(PendingIntent.getActivity(this, 0, open, lasting))
        .setCategory(NotificationCompat.CATEGORY_PROGRESS)
        .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setSilent(true)
    if (notice == null) return shown.setProgress(0, 0, true).build()
    if (notice.about.isNotEmpty()) shown.setSubText(notice.about)
    shown.setProgress(100, notice.percent ?: 0, notice.percent == null)
    if (notice.cancels != null) {
        shown.addAction(R.drawable.ic_pause, tr("Pause"), button(DownloadButtons.PAUSE))
        shown.addAction(R.drawable.ic_x, tr("Cancel"), button(DownloadButtons.CANCEL, notice.cancels))
    }
    return shown.build()
}
