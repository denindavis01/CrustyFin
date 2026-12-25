package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.BuildConfig
import io.github.denindavis01.crustyfin.Updates
import io.github.denindavis01.crustyfin.core.AppUpdate
import io.github.denindavis01.crustyfin.core.Changes
import io.github.denindavis01.crustyfin.install
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlin.math.roundToInt

/** A new version: what it brings, in brief, and the way to get it. */
@Composable
fun UpdateCard(updates: Updates) {
    val update = updates.found ?: return
    // Android's installer opens by itself only while this card is there, not in the middle of a film.
    val context = LocalContext.current
    var installing by remember { mutableStateOf(false) }
    LaunchedEffect(installing, updates.ready) {
        val apk = updates.ready
        if (installing && apk != null) {
            installing = false
            context.install(apk)
        }
    }
    MenuDialog(trf("CrustyFin {} is out", update.version), { updates.open = false }, scrolls = false) { first ->
        Column(Modifier.padding(horizontal = 12.dp), Arrangement.spacedBy(10.dp)) {
            val about = listOf(trf("You have {}", BuildConfig.VERSION_NAME), update.megabytes()).filter(String::isNotEmpty)
            Label(about.joinToString(" • "), style = fonts.small, color = colors.textMuted)
            News(update.changes)
            updates.problem?.let { Label(it, style = fonts.small, color = colors.error, lines = 3) }
            val percent = updates.progress
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(5.dp, Alignment.End), Alignment.CenterVertically) {
                PillButton(if (percent == null) tr("Not now") else tr("Close"), { updates.open = false })
                val name = when {
                    percent != null -> trf("Downloading… {}%", percent)
                    updates.ready != null -> tr("Install")
                    else -> tr("Update")
                }
                // It stays a button while it counts, or a remote would lose its place.
                PillButton(name, {
                    installing = true
                    if (updates.ready?.exists() != true) updates.download()
                }, first, filled = true)
            }
        }
    }
}

/** The headlines of the changelog, as many as fit without a remote having to scroll. */
@Composable
private fun News(changes: List<Changes>) {
    val room = (LocalConfiguration.current.screenHeightDp - 230).coerceIn(80, 320).dp
    Column(Modifier.heightIn(max = room).verticalScroll(rememberScrollState()), Arrangement.spacedBy(4.dp)) {
        val most = if (sizes.isTv) 6 else 8
        var left = most
        changes.forEach { (heading, headlines) ->
            val shown = headlines.take(left)
            left -= shown.size
            if (shown.isNotEmpty()) Label(headingName(heading), Modifier.padding(top = 4.dp), fonts.small, colors.textMuted)
            shown.forEach {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Label("•", style = fonts.label, color = colors.textMuted)
                    Label(it, style = fonts.label, lines = 2)
                }
            }
        }
        val more = changes.sumOf { it.headlines.size } - most
        if (more > 0) Label(trf("and {} more", more), Modifier.padding(top = 4.dp), fonts.small, colors.textMuted)
    }
}

private fun headingName(heading: String) = when (heading) {
    "Added" -> tr("New")
    "Changed" -> tr("Changed")
    "Fixed" -> tr("Fixed")
    "Removed" -> tr("Removed")
    else -> heading
}

/** How big the download is, if that is known. */
fun AppUpdate.megabytes() = if (size > 0uL) trf("{} MB", (size.toDouble() / 1e6).roundToInt()) else ""
