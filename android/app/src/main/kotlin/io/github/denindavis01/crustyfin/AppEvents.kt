package io.github.denindavis01.crustyfin

import android.util.Log
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.CoreEvents
import io.github.denindavis01.crustyfin.core.CoreException
import io.github.denindavis01.crustyfin.tr
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.flow.update

/** Carries what the core reports, from its threads to the screens. */
class AppEvents : CoreEvents {
    // A screen loads everything again after a change, so losing the oldest of many is harmless.
    private val changed = MutableSharedFlow<CoreEvent>(
        extraBufferCapacity = 64,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )
    val changes = changed.asSharedFlow()
    val messages = Channel<CoreEvent.Message>(Channel.UNLIMITED)


    /** Counts up when the list of downloads may be another. While one runs that is all the time, so no screen hears of it in [changes]. */
    private val downloadsChanged = MutableStateFlow(0)
    val downloads = downloadsChanged.asStateFlow()

    override fun onEvent(event: CoreEvent) {
        when (event) {
            is CoreEvent.Message -> messages.trySend(event)
            CoreEvent.DownloadsChanged -> downloadsChanged.update { it + 1 }
            else -> {
                changed.tryEmit(event)
                // Each account has its own.
                if (event == CoreEvent.AccountChanged || event == CoreEvent.ServersChanged) downloadsChanged.update { it + 1 }
            }
        }
    }

    fun say(text: String, isError: Boolean = false) {
        messages.trySend(CoreEvent.Message(text, isError, null))
    }

    /**
     * Runs [load] now, and again after each change [matters] picks. Changes that arrive while it runs
     * lead to one more run, not one each. A page that is being loaded changes nothing elsewhere.
     */
    suspend fun keepLoaded(matters: (CoreEvent) -> Boolean, load: suspend () -> Unit) {
        val start = CoreEvent.ItemChanged("", "")
        changed.onSubscription { emit(start) }
            .filter { it === start || it !is CoreEvent.PageArrived && matters(it) }
            .conflate()
            .collect { load() }
    }

    /** Runs [work], showing what went wrong as a message. Returns whether it worked. */
    suspend fun attempt(work: suspend () -> Unit): Boolean = try {
        work()
        true
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        if (e !is CoreException) Log.e("crustyfin", "A fault in the app", e)
        say(e.forPeople(), isError = true)
        false
    }
}

/** The core writes its errors for people; anything else is a fault in the app. */
fun Throwable.forPeople(): String = (this as? CoreException.Failed)?.detail ?: tr("Something went wrong")
