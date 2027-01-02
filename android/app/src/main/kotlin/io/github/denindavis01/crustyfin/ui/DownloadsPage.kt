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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

/** What is on this device, what is on its way, and where it goes. [onSignIn] is there when the server turned the sign-in down. */
@Composable
fun DownloadsScreen(core: AppCore, onSignIn: (() -> Unit)?) {
    val context = LocalContext.current
    val navigator = LocalNavigator.current
    val downloader = LocalDownloader.current
    val downloads = core.downloads
    val list by downloads.list.collectAsStateWithLifecycle()
    val metered by downloads.metered.collectAsStateWithLifecycle()
    val net by downloads.net.collectAsStateWithLifecycle()
    val focus = rememberFocusKeeper(list)
    var choosing by remember { mutableStateOf(false) }
    var unsent by remember { mutableStateOf(0) }
    val all = list ?: return Loading()
    val doneCount = all.count { it.state == DownloadState.DONE }
    LaunchedEffect(all.size, doneCount) { downloads.lookAtPlaces() }
    LaunchedEffect(Unit) { core.events.keepLoaded({ true }) { core.events.attempt { unsent = core.ask { unsentTitles() }.toInt() } } }
    val (done, coming) = all.partition { it.state == DownloadState.DONE }
    val inOrder = remember(done) {
        done.sortedWith(compareBy({ (it.show ?: it.title).lowercase() }, { it.season }, { it.episode }))
    }
    val (shows, movies) = inOrder.partition { it.show != null }
    focus.StaysIn((coming + movies + shows).map { "download/${it.id}" })

    fun LazyListScope.part(name: String, those: List<Download>, end: @Composable () -> Unit = {}) {
        if (those.isEmpty()) return
        item(name) {
            Row(Modifier.fillMaxWidth().padding(start = 14.dp, top = 22.dp, bottom = 6.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                Label(name, style = fonts.section)
                end()
            }
        }
        items(those, { it.id }) { one ->
            val (text, trouble) = one.status(net, metered == true, context::bytes)
            val act = { one.act(core, navigator) }
            val row = Modifier.keepsFocus(focus, "download/${one.id}").plays(act.takeIf { one.state == DownloadState.DONE })
            DownloadRow(one, text, trouble, row, { downloader.open(one) }, act)
        }
    }

    Box(Modifier.fillMaxSize(), Alignment.TopCenter) {
        LazyColumn(
            Modifier.widthIn(max = 680.dp).fillMaxSize(),
            contentPadding = PaddingValues(horizontal = if (sizes.isTv) 24.dp else 12.dp, vertical = sizes.topMargin),
        ) {
            item("title") {
                Column(Modifier.statusBarsPadding().padding(horizontal = 14.dp), Arrangement.spacedBy(4.dp)) {
                    Label(tr("Downloads"), style = fonts.title)
                    val size = all.sumOf { it.received.toLong() }
                    val about = listOfNotNull(
                        if (all.isEmpty()) null else titleCount(all.size),
                        if (all.isEmpty()) null else context.bytes(size),
                        downloads.place?.let { trf("{} free", context.bytes(it.free)) },
                    )
                    Label(about.joinToString(" • "), style = fonts.small, color = colors.textMuted)
                    if (all.isEmpty()) Label(
                        tr("Nothing downloaded yet. The download button on the page of a movie or an episode puts it here, to watch without the server."),
                        Modifier.padding(top = 12.dp), color = colors.textSecondary, lines = 5,
                    )
                    if (unsent > 0) Label(
                        if (unsent == 1) {
                            tr("How far you watched 1 title is saved here, and sent when its server answers")
                        } else {
                            trf("How far you watched {} titles is saved here, and sent when their server answers", unsent)
                        },
                        Modifier.padding(top = 8.dp), fonts.small, colors.textSecondary, lines = 3,
                    )
                }
            }
            item("settings") {
                Column(
                    Modifier.padding(top = 14.dp).fillMaxWidth().background(colors.surface, PanelShape).border(1.dp, colors.border, PanelShape).padding(4.dp),
                ) {
                    onSignIn?.let {
                        val why = tr("The server no longer accepts the saved sign-in. What is here still plays.")
                        Line(tr("Sign in again"), why, Modifier.keepsFocus(focus, "sign-in"), R.drawable.ic_user, onClick = it)
                    }
                    ToggleLine(
                        tr("Only on Wi-Fi"), tr("Not over mobile data, or a hotspot that counts as such"), metered != true,
                        Modifier.keepsFocus(focus, "wifi", first = true),
                    ) { downloads.setMetered(!it) }
                    val place = downloads.place
                    if (downloads.places.size > 1 || place == null) {
                        val where = place?.let { "${it.name} • ${trf("{} free", context.bytes(it.free))}" }
                        Line(
                            tr("Keep new downloads on"), where ?: tr("Storage not connected"), Modifier.keepsFocus(focus, "place"), R.drawable.ic_hard_drive,
                        ) { choosing = true }
                    }
                }
            }
            part(tr("In progress"), coming) {
                if (coming.size < 2) return@part
                if (coming.any { it.state != DownloadState.PAUSED && it.state != DownloadState.FAILED }) {
                    PillButton(tr("Pause all"), { downloads.pauseAll() }, Modifier.keepsFocus(focus, "all"))
                } else if (coming.any { it.state == DownloadState.PAUSED }) {
                    PillButton(tr("Resume all"), { downloads.resumeAll() }, Modifier.keepsFocus(focus, "all"))
                }
            }
            part(tr("Movies"), movies)
            part(tr("TV Shows"), shows)
        }
        StatusBarShade()
    }
    if (choosing) MenuDialog(tr("Keep new downloads on"), { choosing = false }) { first ->
        downloads.places.forEachIndexed { i, place ->
            MenuLine(
                place.name, if (i == 0) first else Modifier, R.drawable.ic_hard_drive, trf("{} free", context.bytes(place.free)),
                chosen = place == downloads.place,
            ) {
                choosing = false
                downloads.keepIn(place)
            }
        }
        Label(
            tr("Those you have stay where they are. Without its storage a download doesn't play."),
            Modifier.padding(horizontal = 12.dp, vertical = 8.dp), fonts.small, colors.textMuted, lines = 3,
        )
    }
}

@Composable
private fun DownloadRow(one: Download, status: String, trouble: Boolean, modifier: Modifier, onOpen: () -> Unit, onMain: () -> Unit) = Row(
    modifier.pressable(CardShape, onOpen, onOpen, grow = 1.01f).fillMaxWidth().padding(horizontal = 14.dp, vertical = 8.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    Picture(
        one.poster, 46.dp, Modifier.size(46.dp, 68.dp).clip(RoundedCornerShape(6.dp)),
        missing = if (one.show != null) R.drawable.ic_tv else R.drawable.ic_film,
    )
    Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
        Label(one.title, style = fonts.label)
        val about = listOf(one.subtitle, if (one.isUpdate) tr("Newer file") else "").filter { it.isNotEmpty() }.joinToString(" • ")
        if (about.isNotEmpty()) Label(about, style = fonts.small, color = colors.textMuted)
        Label(status, style = fonts.small, color = if (trouble) colors.error else colors.textSecondary, lines = if (trouble) 3 else 1)
        if (one.state != DownloadState.DONE && one.percent > 0) ProgressBar(one.percent / 100f, Modifier.padding(top = 3.dp))
    }
    // With a remote the menu has it, one press away.
    if (!sizes.isTv) one.mainAction().let { RoundButton(it.icon, it.name, onMain) }
}
