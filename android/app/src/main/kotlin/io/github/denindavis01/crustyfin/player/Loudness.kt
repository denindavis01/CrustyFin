package io.github.denindavis01.crustyfin.player

import android.content.Context
import android.media.AudioManager
import kotlin.math.roundToInt

/** The TV shows its own volume bar, so that those who are watching know why the sound changes. */
private const val SHOWN = AudioManager.FLAG_SHOW_UI

/** How loud the device is, for a remote that shows and changes it. */
interface Loudness {
    /** 0 to 100. While it is muted, what it goes back to. */
    val percent: Int
    var muted: Boolean

    fun set(percent: Double)
}

/**
 * The device's own volume for videos and music. Some TVs, such as those with Android 7, don't let an app
 * go down to nothing. There the video itself plays without sound, which [silenceVideo] sees to.
 */
class DeviceLoudness(private val sound: AudioManager) : Loudness {
    private val most = sound.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
    private var last = 0

    /** Where the device's volume was when the video went silent instead. */
    private var silentAt: Int? = null

    /** Set for each video, which is as silent as the one before. */
    var silenceVideo: (Boolean) -> Unit = {}
        set(how) {
            field = how
            how(silentAt != null)
        }

    private val volume get() = sound.getStreamVolume(AudioManager.STREAM_MUSIC)

    override val percent: Int
        get() {
            // Muted, it says 0.
            if (!muted) last = (volume * 100f / most).roundToInt()
            return last
        }

    override var muted: Boolean
        get() {
            // Whoever changes the volume there wants to hear something.
            if (silentAt != null && silentAt != volume) makeSilent(null)
            return silentAt != null || sound.isStreamMute(AudioManager.STREAM_MUSIC)
        }
        set(on) = change(silent = on) {
            sound.adjustStreamVolume(AudioManager.STREAM_MUSIC, if (on) AudioManager.ADJUST_MUTE else AudioManager.ADJUST_UNMUTE, SHOWN)
        }

    override fun set(percent: Double) {
        val steps = (percent.coerceIn(0.0, 100.0) / 100 * most).roundToInt()
        // Android calls a volume of 0 muted.
        change(silent = steps == 0) { sound.setStreamVolume(AudioManager.STREAM_MUSIC, steps, SHOWN) }
        if (steps == 0) last = 0
    }

    private fun change(silent: Boolean, how: () -> Unit) {
        try {
            how()
        } catch (_: SecurityException) {
            // To such a TV it is the same as "Do not disturb".
        }
        makeSilent(volume.takeIf { silent && !sound.isStreamMute(AudioManager.STREAM_MUSIC) })
    }

    private fun makeSilent(at: Int?) {
        silentAt = at
        silenceVideo(at != null)
    }
}

/** The device's sound. Nothing when another device, such as an amplifier, has the volume. */
fun Context.adjustableSound(): AudioManager? = getSystemService(AudioManager::class.java).takeIf { !it.isVolumeFixed }
