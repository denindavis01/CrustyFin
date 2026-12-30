package io.github.denindavis01.crustyfin.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.goesOn

/** Test builds, which only reach the test servers, have what isn't ready for people yet. */
const val TRIALS = BuildConfig.TEST_SERVERS != ""

/** Drives downloads before there are buttons for them. Its texts stay English: nobody but us sees them. */
@Composable
fun DownloadsTrialScreen(core: AppCore) {
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val downloads = core.downloads
    val focus = rememberFocusKeeper(Unit)
    val list by downloads.list.collectAsStateWithLifecycle()
    val metered by downloads.metered.collectAsStateWithLifecycle()
    val net by downloads.net.collectAsStateWithLifecycle()
    val permit by downloads.permit.collectAsStateWithLifecycle()
    var titles by remember { mutableStateOf(emptyList<Card>()) }
    LaunchedEffect(Unit) {
        core.events.attempt {
            val all = core.ask { home() }.rows.flatMap { it.cards }
            titles = all.filter { it.kind == ItemKind.MOVIE || it.kind == ItemKind.EPISODE }.distinctBy { it.id }.take(30)
        }
    }
    // Whatever the answer is, downloads go on: without it there is only no notification.
    val asking = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    fun askForNotifications() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val permission = Manifest.permission.POST_NOTIFICATIONS
        if (context.checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) asking.launch(permission)
    }

    fun Download.about(): String {
        val sizes = listOfNotNull(received, size).joinToString(" of ") { Formatter.formatFileSize(context, it.toLong()) }
        return listOfNotNull(state.name, problem?.toString(), sizes).joinToString(" • ")
    }

    SettingsPage("Downloads (trial)", focus, if (sizes.isTv) null else ({ navigator.back() })) {
        panel("Now") {
            Label("Network: $net", Modifier.padding(horizontal = 14.dp, vertical = 6.dp))
            Label("Works in the background: ${permit != null}", Modifier.padding(horizontal = 14.dp, vertical = 6.dp))
            Toggle("Use mobile data too", "", metered == true, "metered", first = true) { downloads.setMetered(it) }
            Line("Pause all", "", Modifier.keepsFocus(focus, "pause"), R.drawable.ic_pause) { downloads.pauseAll() }
        }
        panel("On this device") {
            list.orEmpty().forEach { one ->
                Line(one.title, one.about(), Modifier.keepsFocus(focus, "download/${one.id}"), end = {
                    RoundButton(R.drawable.ic_trash2, "Remove", { downloads.remove(one.id) })
                }) {
                    when {
                        one.goesOn -> downloads.pause(one.id)
                        one.state != DownloadState.DONE -> downloads.resume(one.id)
                    }
                }
            }
        }
        panel("To download") {
            titles.forEach { card ->
                Line(card.title, card.subtitle, Modifier.keepsFocus(focus, "title/${card.id}"), R.drawable.ic_cloud_download) {
                    askForNotifications()
                    downloads.add(card.key)
                }
            }
        }
    }
}
