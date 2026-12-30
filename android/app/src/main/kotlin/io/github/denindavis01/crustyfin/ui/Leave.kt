package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.LeftBehind
import io.github.denindavis01.crustyfin.core.Leaving
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

/** Someone is about to leave: [title] asks about it. */
class Leave(val how: Leaving, val title: String)

private fun LeftBehind.isNothing() = downloads == 0u && unsent == 0u

/** What would be lost, said before it is. */
fun LeftBehind.lines(everyone: Boolean, size: (Long) -> String): List<String> = buildList {
    val (count, bytes) = downloads.toInt() to size(this@lines.size.toLong())
    if (count > 0) add(
        when {
            everyone && count == 1 -> trf("1 download from this server ({}) will be deleted, whichever profile it belongs to.", bytes)
            everyone -> trf("{} downloads from this server ({}) will be deleted, for all of its profiles.", count, bytes)
            count == 1 -> trf("There is 1 download on this device ({}).", bytes)
            else -> trf("There are {} downloads on this device ({}).", count, bytes)
        },
    )
    if (unsent > 0u) add(
        when {
            everyone -> tr("The server hasn't heard yet of everything you watched. What it hasn't heard is lost when you remove it.")
            unsent == 1u -> tr("The server hasn't heard yet how far you watched 1 title. If you don't keep that, it is lost.")
            else -> trf("The server hasn't heard yet how far you watched {} titles. If you don't keep that, it is lost.", unsent.toInt())
        },
    )
    if (!everyone) add(tr("What you keep stays hidden from other profiles and is here again when you sign in with this profile."))
    if (someAway) add(tr("Some of it is on a storage that isn't connected. If you delete now, those files stay there."))
}

/** Asks what becomes of downloads and of progress the server hasn't heard of. When there is neither, nobody is asked. */
@Composable
fun LeaveDialog(core: AppCore, leave: Leave, onClose: () -> Unit) {
    val context = LocalContext.current
    val everyone = leave.how is Leaving.RemoveServer
    var left by remember { mutableStateOf<LeftBehind?>(null) }
    var telling by remember { mutableStateOf(false) }
    fun go(keep: Boolean) {
        onClose()
        core.act { leave(leave.how, keep) }
    }
    LaunchedEffect(leave) {
        val known = core.events.attempt { left = core.ask { leftBehind(leave.how) } }
        val now = left
        if (!known || now == null) return@LaunchedEffect onClose()
        if (now.unsent > 0u) {
            telling = true
            core.events.attempt {
                core.ask { catchUpBefore(leave.how) }
                left = core.ask { leftBehind(leave.how) }
            }
            telling = false
        }
        // Without a word when nothing is lost.
        if (left?.isNothing() == true) go(keep = false)
    }
    val now = left?.takeUnless { it.isNothing() } ?: return
    MenuDialog(leave.title, onClose) { first ->
        Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 8.dp), Arrangement.spacedBy(8.dp)) {
            now.lines(everyone, context::bytes).forEach { Label(it, color = colors.textSecondary, lines = 6) }
            if (telling) Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(Modifier.size(14.dp), colors.textSecondary, strokeWidth = 2.dp)
                Label(tr("Telling the server what you watched…"), style = fonts.small, color = colors.textMuted)
            }
        }
        // What is lost is only known once the server was told, which takes 12 seconds at most.
        if (!everyone) {
            MenuLine(tr("Keep for next time"), if (telling) Modifier else first, R.drawable.ic_hard_drive, enabled = !telling) { go(keep = true) }
        }
        MenuLine(tr("Cancel"), if (everyone || telling) first else Modifier, R.drawable.ic_x, onClick = onClose)
        val delete = when {
            everyone -> tr("Delete and remove")
            now.downloads > 0u -> tr("Delete")
            else -> tr("Don't keep")
        }
        MenuLine(delete, icon = R.drawable.ic_trash2, enabled = !telling) { go(keep = false) }
    }
}
