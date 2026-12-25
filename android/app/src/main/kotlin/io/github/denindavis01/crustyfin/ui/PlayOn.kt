package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemoteRefusal
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

/** What a line of the list says about a device that isn't the one that plays, or null. */
fun RemoteDevice.remark(): String? = when (refusal) {
    RemoteRefusal.NOT_ON_ITS_SERVERS -> tr("Not signed in to this title's server")
    RemoteRefusal.CANT_PLAY_NOW -> if (playing != null) tr("Playing in another player") else tr("Can't play right now")
    null -> playing?.let { trf("Replaces {}", it.title) }
}

/** Those that can play the title come first. Their order says nothing about what plays. */
fun List<RemoteDevice>.inOrder() = sortedBy { it.refusal != null }

@Composable
fun thisDevice(): String = if (LocalConfiguration.current.smallestScreenWidthDp >= 600) tr("This tablet") else tr("This phone")

/** The devices that can play [item], as known and then as they are now. */
@Composable
fun devicesFor(core: AppCore, item: ItemKey?, known: List<RemoteDevice> = core.devices.known): List<RemoteDevice> {
    var devices by remember(item) { mutableStateOf(known) }
    LaunchedEffect(item) { devices = core.devices.ask(item) }
    return devices
}

/**
 * Where to play a title. [here] is null where the phone isn't offered. The device [now] has it already, and what the
 * others play is offered below when [onOther] opens it.
 */
@Composable
fun PlayOnDialog(
    devices: List<RemoteDevice>,
    now: String?,
    onClose: () -> Unit,
    here: (() -> Unit)? = null,
    onOther: ((RemoteDevice) -> Unit)? = null,
    onDevice: ((RemoteDevice) -> Unit)?,
) = MenuDialog(if (onDevice == null) tr("Also playing") else tr("Play on"), onClose) { first ->
    fun choose(act: () -> Unit) {
        onClose()
        act()
    }
    if (here != null) MenuLine(thisDevice(), first, R.drawable.ic_smartphone) { choose(here) }
    if (onDevice != null) {
        devices.inOrder().forEachIndexed { i, device ->
            val chosen = device.id == now
            MenuLine(
                device.name, if (here == null && i == 0) first else Modifier, R.drawable.ic_monitor,
                detail = if (chosen) null else device.remark(), chosen = chosen, enabled = chosen || device.refusal == null,
            ) { choose { if (!chosen) onDevice(device) } }
        }
    }
    val others = devices.filter { it.id != now && it.playing?.controllable == true }
    if (onOther != null && others.isNotEmpty()) {
        if (onDevice != null) Label(tr("Also playing"), Modifier.padding(start = 12.dp, top = 14.dp, bottom = 4.dp), fonts.small, colors.textMuted)
        others.forEach { MenuLine(it.name, icon = R.drawable.ic_play_filled, detail = it.playing?.title) { choose { onOther(it) } } }
    }
}

/** What another device plays, above the bottom bar. It opens that device's page. */
@Composable
fun PlayingLine(device: RemoteDevice, modifier: Modifier = Modifier, onOpen: () -> Unit) {
    val playing = device.playing ?: return
    Column(modifier.fillMaxWidth().background(colors.recessed)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
        Row(
            Modifier
                .semantics(mergeDescendants = true) {}
                .pressable(RectangleShape, onOpen, grow = 1f)
                .fillMaxWidth()
                .heightIn(min = 60.dp)
                .padding(horizontal = sizes.sideMargin, vertical = 6.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            Picture(playing.poster, 32.dp, Modifier.size(32.dp, 48.dp).clip(RoundedCornerShape(6.dp)), missing = R.drawable.ic_film)
            Column(Modifier.weight(1f)) {
                Label(playing.title, style = fonts.label)
                Label(
                    if (playing.paused) trf("Paused on {}", device.name) else trf("Playing on {}", device.name),
                    style = fonts.small, color = colors.textSecondary,
                )
            }
            Glyph(R.drawable.ic_monitor_smartphone, colors.textSecondary, 20.dp)
        }
    }
}
