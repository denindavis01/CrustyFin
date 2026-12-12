package com.crustyfin.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.delay
import androidx.media3.common.MediaItem as PlayerMediaItem

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
fun PlayerScreen(model: AppViewModel, playback: PlaybackResponse) {
    val context = LocalContext.current
    var useTranscoding by remember(playback.item.id) { mutableStateOf(false) }
    var playbackFailed by remember(playback.item.id) { mutableStateOf(false) }
    var startReported by remember(playback.item.id) { mutableStateOf(false) }
    val player = remember(playback.item.id) {
        ExoPlayer.Builder(context)
            .setHandleAudioBecomingNoisy(true)
            .build()
            .apply {
                val audioAttributes = AudioAttributes.Builder()
                    .setUsage(C.USAGE_MEDIA)
                    .setContentType(if (playback.isAudio) C.AUDIO_CONTENT_TYPE_MUSIC else C.AUDIO_CONTENT_TYPE_MOVIE)
                    .build()
                setAudioAttributes(audioAttributes, true)
                setWakeMode(C.WAKE_MODE_LOCAL)
            }
    }

    LaunchedEffect(useTranscoding) {
        val originalResumeMs = playback.startPositionSeconds * 1_000
        val sourcePosition = if (useTranscoding) {
            val directPosition = player.currentPosition.coerceAtLeast(0)
            if (directPosition <= 1_000 && originalResumeMs > 5_000) originalResumeMs else directPosition
        } else {
            originalResumeMs
        }
        val resumeAt = sourcePosition
        val url = if (useTranscoding) playback.transcodingUrl else playback.streamUrl
        val dataSourceFactory = DefaultHttpDataSource.Factory()
            .setDefaultRequestProperties(mapOf("Authorization" to playback.authorizationHeader))
            .setUserAgent("CrustyFin Android")
        val sourceFactory = DefaultMediaSourceFactory(context).setDataSourceFactory(dataSourceFactory)
        player.setMediaSource(sourceFactory.createMediaSource(PlayerMediaItem.fromUri(url)), resumeAt)
        player.prepare()
        player.playWhenReady = true
        if (!startReported) {
            model.reportPlayback(playback, "start", resumeAt / 1000.0, false)
            startReported = true
        }
    }

    LaunchedEffect(player) {
        while (true) {
            delay(10_000)
            model.reportPlayback(
                playback,
                "progress",
                player.currentPosition.coerceAtLeast(0) / 1000.0,
                !player.isPlaying,
            )
        }
    }

    DisposableEffect(player) {
        val listener = object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                if (!useTranscoding) {
                    useTranscoding = true
                } else {
                    playbackFailed = true
                }
            }
        }
        player.addListener(listener)
        onDispose {
            player.removeListener(listener)
            val rawPosition = player.currentPosition.coerceAtLeast(0) / 1000.0
            val duration = player.duration.coerceAtLeast(0) / 1000.0
            val position = when {
                player.playbackState == Player.STATE_ENDED && duration > 0 -> duration
                rawPosition <= 0.1 && playback.startPositionSeconds > 5 -> playback.startPositionSeconds.toDouble()
                else -> rawPosition
            }
            val paused = !player.isPlaying
            player.release()
            model.reportPlayback(playback, "stop", position, paused)
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black),
    ) {
        AndroidView(
            factory = { viewContext ->
                PlayerView(viewContext).apply {
                    useController = true
                    controllerShowTimeoutMs = 4_000
                    this.player = player
                }
            },
            update = { view ->
                view.player = player
            },
            modifier = Modifier.fillMaxSize(),
        )
        if (playbackFailed) {
            Text(
                "Playback failed on this device",
                color = Color.White,
                modifier = Modifier.align(Alignment.Center),
            )
        }
        TextButton(
            onClick = model::back,
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(8.dp),
        ) {
            Text("Back", color = Color.White)
        }
    }
}
