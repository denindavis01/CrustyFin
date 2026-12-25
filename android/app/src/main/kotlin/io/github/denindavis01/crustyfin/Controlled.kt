package io.github.denindavis01.crustyfin

import android.util.Log
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteOrder
import io.github.denindavis01.crustyfin.core.RemoteOrders
import io.github.denindavis01.crustyfin.player.PlayOrder
import io.github.denindavis01.crustyfin.player.PlayerModel
import kotlinx.coroutines.channels.Channel

/** Nobody means more than that. */
private const val MOST_WAITING = 64

/** What a controlled device has to do with. */
interface Stage {
    /** What the player is being opened for, until it is there. */
    var order: PlayOrder?
    val player: PlayerModel?

    /** Plays [order] in place of anything else. */
    fun open(order: PlayOrder)
}

/** A TV that does what the account's other devices ask, one thing after the other. */
class Controlled(private val stage: Stage) : RemoteOrders {
    private val waiting = Channel<() -> Unit>(MOST_WAITING)

    override fun onOrder(order: RemoteOrder) = add { carryOut(order) }

    override fun onForgotten(serverId: String) = add { playerFrom(serverId)?.tellAgain() }

    private fun add(work: () -> Unit) {
        if (waiting.trySend(work).isFailure) Log.w("crustyfin", "Too many remote orders at once; one was dropped")
    }

    suspend fun run() {
        for (work in waiting) work()
    }

    /** Orders are only for a video from the server they came through, while it plays. */
    private fun playerFrom(serverId: String) = stage.player?.takeIf { !it.closed && it.serverId == serverId }

    private fun carryOut(order: RemoteOrder) {
        if (!order.isCurrent()) return
        order.title()?.let { return stage.open(PlayOrder(it, sent = order)) }
        val command = order.command() ?: return
        // The player may not have come to it yet.
        if (command == RemoteCommand.Stop && stage.order?.sent?.serverId() == order.serverId()) stage.order = null
        playerFrom(order.serverId())?.obey(command)
    }
}
