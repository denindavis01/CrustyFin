package io.github.denindavis01.crustyfin.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.core.Choice
import io.github.denindavis01.crustyfin.core.PlaybackSettings
import io.github.denindavis01.crustyfin.core.PlayerSettings
import io.github.denindavis01.crustyfin.core.SkipOffer
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf

/** How far a step can go, and how long a skip button can show. The core takes no others. */
private val StepSecs = listOf(5, 10, 15, 20, 30, 60)
private val OfferSecs = listOf(3, 5, 10, 15, 30)

private val SkipOffer.label
    get() = when (this) {
        SkipOffer.ALL -> tr("For everything that is known")
        SkipOffer.INTROS_AND_CREDITS -> tr("For intros and credits")
        SkipOffer.INTROS -> tr("For intros")
        SkipOffer.NOTHING -> tr("Never")
    }

/** How the player behaves on this device. */
@Composable
fun PlayerSettingsScreen(core: AppCore) {
    val navigator = LocalNavigator.current
    var settings by remember { mutableStateOf<PlayerSettings?>(null) }
    var playback by remember { mutableStateOf<PlaybackSettings?>(null) }
    LaunchedEffect(Unit) {
        core.events.attempt {
            playback = core.ask { playbackSettings() }
            settings = core.ask { playerSettings() }
        }
    }
    val now = settings ?: return
    val skipping = playback ?: return
    fun save(next: PlayerSettings) {
        settings = next
        core.act { setPlayerSettings(next) }
    }
    val isTv = sizes.isTv
    val seconds = { secs: Int -> trf("{} seconds", secs) }
    SettingsPage(tr("Player"), rememberFocusKeeper(Unit), if (isTv) null else ({ navigator.back() })) {
        if (!isTv) {
            panel(tr("Gestures")) {
                Toggle(tr("Brightness and volume"), tr("Swipe up or down on the left or the right side"), now.swipeLevels, "levels") {
                    save(now.copy(swipeLevels = it))
                }
                if (now.swipeLevels) {
                    Toggle(tr("Remember the brightness"), tr("The next video is as bright as you left the last"), now.rememberBrightness, "remember") {
                        save(now.copy(rememberBrightness = it, brightness = null))
                    }
                }
                Toggle(tr("Seek"), tr("Swipe sideways"), now.swipeSeek, "swipe-seek") { save(now.copy(swipeSeek = it)) }
                Toggle(tr("Zoom"), tr("Pinch to fill the screen or to see the whole picture"), now.pinchZoom, "pinch") { save(now.copy(pinchZoom = it)) }
                Toggle(tr("Change chapters"), tr("Hold the left or the right side"), now.holdChapters, "hold") { save(now.copy(holdChapters = it)) }
            }
        }
        panel(tr("Picture")) {
            Toggle(tr("Fill the screen"), tr("Videos start without black bars, with their edges cut off"), now.startFilled, "filled", first = isTv) {
                save(now.copy(startFilled = it))
            }
        }
        panel(tr("Seeking")) {
            Number("back", tr("Step back"), StepSecs, now.backSecs, seconds) { save(now.copy(backSecs = it)) }
            Number("forward", tr("Step forward"), StepSecs, now.forwardSecs, seconds) { save(now.copy(forwardSecs = it)) }
            Toggle(tr("Chapter marks"), tr("Gaps in the time bar where chapters begin"), now.chapterMarks, "marks") { save(now.copy(chapterMarks = it)) }
            Toggle(tr("Preview pictures"), tr("Shows where you are going, if the server has them"), now.seekPictures, "pictures") {
                save(now.copy(seekPictures = it))
            }
            if (!isTv && now.swipeSeek && now.seekPictures) {
                Toggle(tr("Preview pictures while swiping"), "", now.swipePictures, "swipe-pictures") { save(now.copy(swipePictures = it)) }
            }
        }
        panel(tr("Skipping")) {
            val offers = SkipOffer.entries
            Setting("offer", tr("Skip button"), Choice(offers.map { it.label }, offers.indexOf(now.skipOffer).toUInt())) {
                save(now.copy(skipOffer = offers[it.toInt()]))
            }
            if (now.skipOffer != SkipOffer.NOTHING) {
                Number("offer-secs", tr("It shows for"), OfferSecs, now.skipOfferSecs, seconds) { save(now.copy(skipOfferSecs = it)) }
            }
            Toggle(tr("Skip intros"), tr("Without asking, where they are known"), skipping.skipIntros, "skip-intros") {
                val next = skipping.copy(skipIntros = it)
                playback = next
                core.act { setPlaybackSettings(next) }
            }
            Toggle(tr("Skip credits"), tr("Without asking, where they are known"), now.skipCredits, "skip-credits") { save(now.copy(skipCredits = it)) }
        }
    }
}
