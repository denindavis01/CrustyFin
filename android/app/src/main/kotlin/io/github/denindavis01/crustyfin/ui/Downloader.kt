package io.github.denindavis01.crustyfin.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.Net
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadAnswer
import io.github.denindavis01.crustyfin.core.DownloadProblem
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.VersionKey
import io.github.denindavis01.crustyfin.goesOn
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.deviceCaps
import io.github.denindavis01.crustyfin.serves
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

fun Context.bytes(count: Long): String = Formatter.formatFileSize(this, count)

/** The download of [card], in the file [version] when one is named. A title can be on several servers. */
fun List<Download>.of(card: Card, version: VersionKey? = null): Download? {
    if (version != null) {
        val server = version.serverId ?: card.key.serverId
        return find { it.version.sourceId == version.sourceId && it.key.serverId == server }
    }
    val copies = card.copies.map { it.serverId to it.itemId } + (card.key.serverId to card.key.itemId)
    // Its own server may be away while the card is another one's.
    return find { one -> (one.key.serverId to one.key.itemId) in copies || one.copies.any { (it.serverId to it.itemId) in copies } }
}

/** From 0 to 100, and that only once the whole file was checked. */
val Download.percent
    get() = when {
        state == DownloadState.DONE -> 100
        else -> size?.toLong()?.takeIf { it > 0 }?.let { (received.toLong() * 100 / it).toInt().coerceIn(0, 99) } ?: 0
    }

/** How far it is, in a word or two, with a picture for it. */
fun Download.label(): Pair<Int, String> = when (state) {
    DownloadState.DONE -> R.drawable.ic_hard_drive to tr("Downloaded")
    DownloadState.RUNNING -> R.drawable.ic_cloud_download to trf("Downloading… {}%", percent)
    DownloadState.FAILED -> R.drawable.ic_alert_circle to tr("The download failed")
    DownloadState.PAUSED -> R.drawable.ic_pause to tr("Paused")
    else -> R.drawable.ic_clock to tr("Waiting for its turn")
}

/** Why it waits or failed, and what helps. */
fun DownloadProblem.text(server: String, size: (Long) -> String): String = when (this) {
    DownloadProblem.Network -> trf("Waiting for {} to answer", server)
    DownloadProblem.SignIn -> trf("Waiting until you sign in to {} again", server)
    DownloadProblem.StorageMissing -> tr("Storage not connected")
    is DownloadProblem.Space -> trf("Not enough space: {} needed, {} free (1 GB always stays free)", size(needed.toLong()), size(free.toLong()))
    DownloadProblem.FileTooLarge -> tr("This storage can't hold files over 4 GB. Choose another one.")
    DownloadProblem.Storage -> tr("The storage can't be written to")
    DownloadProblem.NotAllowed ->
        trf("{} doesn't let your account download. Its administrator can allow it in the user's settings, with \"Allow media downloads\".", server)
    DownloadProblem.NotAFile -> tr("The server can't send this title as one file")
    DownloadProblem.Gone -> trf("{} doesn't have this file any more", server)
    DownloadProblem.Damaged -> tr("The file was changed or deleted. Try again to download it anew.")
    is DownloadProblem.Server -> status?.let { trf("{} answered with error {}", server, it) } ?: trf("{} sent something unexpected", server)
}

/** What is going on with it, and whether that needs a look. */
fun Download.status(net: Net, metered: Boolean, size: (Long) -> String): Pair<String, Boolean> {
    val soFar = listOfNotNull(received, this.size).map { size(it.toLong()) }.let { if (it.size == 2) trf("{} of {}", it[0], it[1]) else it[0] }
    val why = problem?.text(server, size)
    return when {
        state == DownloadState.DONE -> {
            val all = size((this.size ?: received).toLong())
            // Its storage may be away, or the file gone.
            if (why != null) why to true else listOfNotNull(
                all, if (watched) tr("Watched") else null,
                if (hasNewer) tr("Newer file on the server") else if (gone) tr("No longer on the server") else null,
            ).joinToString(" • ") to false
        }
        state == DownloadState.PAUSED -> "${tr("Paused")} • $soFar" to false
        state == DownloadState.FAILED -> why.orEmpty() to true
        goesOn && !net.serves(metered) -> (if (net == Net.METERED) tr("Waiting for Wi-Fi") else tr("Waiting for a network")) to false
        state == DownloadState.RUNNING -> "$percent% • $soFar" to false
        state == DownloadState.QUEUED -> tr("Waiting for its turn") to false
        else -> why.orEmpty() to true
    }
}

/** Titles that were asked for, which this device can't play by itself. */
private class Doubt(val items: List<ItemKey>, val version: VersionKey?, val page: ULong?, val count: Int)

/** Puts titles on the list of downloads, and asks what has to be asked. */
@Stable
class Downloader(private val core: AppCore, private val context: Context, private val firstAsk: () -> Unit) {
    private var doubt by mutableStateOf<Doubt?>(null)
    private var shown by mutableStateOf<String?>(null)

    fun get(items: List<ItemKey>, version: VersionKey? = null, page: ULong? = null) {
        firstAsk()
        get(Doubt(items, version, page, 0), sure = false)
    }

    /** What can be done with one on the list. */
    fun open(download: Download) {
        shown = download.id
    }

    private fun get(what: Doubt, sure: Boolean) = core.outlasting {
        core.events.attempt {
            val answer = core.ask { download(what.items, what.version, what.page, if (sure) null else context.deviceCaps()) }
            when (answer) {
                is DownloadAnswer.CantPlay -> doubt = Doubt(what.items, what.version, what.page, answer.count.toInt())
                DownloadAnswer.Known -> core.events.say(tr("Everything here is on your Downloads page already"))
                is DownloadAnswer.Added -> tell(answer)
            }
        }
    }

    private suspend fun tell(added: DownloadAnswer.Added) {
        val failed = added.failed
        if (failed != null) {
            return core.events.say(trf("{} titles added to your downloads, but not all: {}", added.count.toInt(), failed), isError = true)
        }
        val downloads = core.downloads
        downloads.lookAtPlaces()
        val size = added.size.toLong().takeIf { it > 0 }?.let(context::bytes)
        val free = downloads.place?.let { trf("{} free", context.bytes(it.free)) }
        val waits = if (downloads.net.value == Net.METERED && downloads.metered.value != true) tr("Waiting for Wi-Fi") else null
        val more = listOfNotNull(size, free, waits).joinToString("") { " • $it" }
        val count = added.count.toInt()
        core.events.say(if (count == 1) trf("Downloading {}{}", added.title, more) else trf("Downloading {} titles{}", count, more))
    }

    @Composable
    fun Dialogs(navigator: Navigator) {
        doubt?.let { asked ->
            val text = if (asked.items.size == 1) {
                if (sizes.isTv) tr("This TV can't play this file without the server") else tr("This phone can't play this file without the server")
            } else {
                trf("Without the server, this device can't play {} of these files", asked.count)
            }
            MenuDialog(text, { doubt = null }) { first ->
                MenuLine(tr("Don't download"), first, R.drawable.ic_x) { doubt = null }
                MenuLine(tr("Download anyway"), icon = R.drawable.ic_cloud_download) {
                    doubt = null
                    get(asked, sure = true)
                }
            }
        }
        val all by core.downloads.list.collectAsStateWithLifecycle()
        val one = all?.find { it.id == shown } ?: return
        DownloadMenu(one, navigator) { shown = null }
    }

    @Composable
    private fun DownloadMenu(one: Download, navigator: Navigator, onClose: () -> Unit) {
        val downloads = core.downloads
        var deleting by remember { mutableStateOf(false) }
        if (deleting) {
            return MenuDialog(trf("Delete {} from this device?", one.title), onClose) { first ->
                MenuLine(tr("Cancel"), first, R.drawable.ic_x, onClick = onClose)
                MenuLine(tr("Delete"), icon = R.drawable.ic_trash2) {
                    onClose()
                    downloads.remove(one.id)
                }
            }
        }
        val net by downloads.net.collectAsStateWithLifecycle()
        val metered by downloads.metered.collectAsStateWithLifecycle()
        MenuDialog(one.title, onClose) { first ->
            val (text, _) = one.status(net, metered == true, context::bytes)
            Label(text, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp), fonts.small, colors.textSecondary, lines = 5)
            val main = one.mainAction()
            MenuLine(main.name, first, main.icon) {
                onClose()
                one.act(core, navigator)
            }
            if (one.hasNewer) MenuLine(tr("Download the newer file"), icon = R.drawable.ic_refresh_cw) {
                onClose()
                downloads.update(one.id)
            }
            MenuLine(tr("Details"), icon = R.drawable.ic_info) {
                onClose()
                navigator.open(one.key)
            }
            MenuLine(tr("Delete"), icon = R.drawable.ic_trash2) { deleting = true }
        }
    }
}

class MainAction(val icon: Int, val name: String)

/** What most people want of it. */
fun Download.mainAction() = when {
    state == DownloadState.DONE -> MainAction(R.drawable.ic_play_filled, tr("Play"))
    state == DownloadState.PAUSED -> MainAction(R.drawable.ic_play_filled, tr("Resume"))
    state == DownloadState.FAILED -> MainAction(R.drawable.ic_refresh_cw, tr("Try again"))
    else -> MainAction(R.drawable.ic_pause, tr("Pause"))
}

fun Download.act(core: AppCore, navigator: Navigator) {
    when (state) {
        DownloadState.DONE -> navigator.play(PlayOrder(key, version))
        DownloadState.PAUSED, DownloadState.FAILED -> core.downloads.resume(id)
        else -> core.downloads.pause(id)
    }
}

val LocalDownloader = compositionLocalOf<Downloader> { error("No downloader") }

private const val ASKED = "asked_for_notifications"

@Composable
fun rememberDownloader(core: AppCore): Downloader {
    val context = LocalContext.current
    // Whatever the answer is, downloads go on: without it there is only no notification.
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val isTv = sizes.isTv
    return remember(core) {
        Downloader(core, context.applicationContext) {
            if (isTv || Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return@Downloader
            val permission = Manifest.permission.POST_NOTIFICATIONS
            val kept = context.getSharedPreferences("downloads", Context.MODE_PRIVATE)
            // Once is enough. Who refuses finds it in the system's settings.
            if (kept.getBoolean(ASKED, false) || context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) return@Downloader
            kept.edit().putBoolean(ASKED, true).apply()
            asking.launch(permission)
        }
    }
}
