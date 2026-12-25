package io.github.denindavis01.crustyfin

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.FileProvider
import io.github.denindavis01.crustyfin.core.AppUpdate
import io.github.denindavis01.crustyfin.core.CoreException
import io.github.denindavis01.crustyfin.core.DownloadProgress
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job

/** Which APK of a release this app is, by the last digit of its version code (see build.gradle.kts). */
fun apkKind(versionCode: Int) = when (versionCode % 10) {
    3 -> "arm64-v8a"
    1 -> "armeabi-v7a"
    else -> "universal"
}

/** New versions of the app itself. */
@Stable
class Updates(private val core: AppCore) {
    var found by mutableStateOf<AppUpdate?>(null)
        private set

    /** Whether the card about [found] is shown. */
    var open by mutableStateOf(false)

    var checking by mutableStateOf(false)
        private set

    /** Someone asked, and there is none. */
    var isNewest by mutableStateOf(false)
        private set

    /** How far the download is, in percent. */
    var progress by mutableStateOf<Int?>(null)
        private set

    /** The downloaded APK, checked. */
    var ready by mutableStateOf<File?>(null)
        private set

    /** Why the download failed. */
    var problem by mutableStateOf<String?>(null)
        private set

    private var work: Job? = null

    /** The app came on screen. Once a day it looks for a new version, and stays quiet when that fails. */
    suspend fun appOpened() {
        try {
            val news = core.ask { checkForUpdate(byItself = true) }
            show(core.ask { knownUpdate() })
            if (news != null) open = true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.i("crustyfin", "No look for a new version: ${e.message}")
        }
    }

    private fun show(update: AppUpdate?) {
        if (update != found) {
            ready = null
            problem = null
        }
        found = update
    }

    fun check() = begin {
        checking = true
        try {
            show(core.ask { checkForUpdate(byItself = false) })
            isNewest = found == null
            open = found != null
        } finally {
            checking = false
        }
    }

    fun download() = begin {
        val update = found ?: return@begin
        ready = null
        problem = null
        progress = 0
        try {
            val heard = object : DownloadProgress {
                override fun onProgress(percent: UInt) {
                    progress = percent.toInt()
                }
            }
            ready = File(core.ask { downloadUpdate(update, heard) })
        } catch (e: CoreException) {
            problem = e.forPeople()
        } finally {
            progress = null
        }
    }

    /** One thing at a time. It goes on when Settings is closed. */
    private fun begin(what: suspend () -> Unit) {
        if (work?.isActive == true) return
        isNewest = false
        work = core.outlasting { core.events.attempt(what) }
    }
}

/**
 * Hands [apk] to Android, which asks before it installs it. That gets a task of its own: in ours, its "Open" would put
 * the new version on top of the installer's pages, where [MainActivity] closes itself.
 */
fun Context.install(apk: File) {
    val uri = FileProvider.getUriForFile(this, "$packageName.updates", apk)
    // The first goes to Android's own installer only. Some devices know just the second.
    @Suppress("DEPRECATION")
    for (action in listOf(Intent.ACTION_INSTALL_PACKAGE, Intent.ACTION_VIEW)) {
        val intent = Intent(action).setDataAndType(uri, "application/vnd.android.package-archive")
        try {
            return startActivity(intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: ActivityNotFoundException) {
            Log.w("crustyfin", "Nothing answers $action")
        }
    }
}
