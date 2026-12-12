package com.crustyfin.mobile

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

private val CrustyFinColors = darkColorScheme(
    primary = Color(0xFFA3E635),
    onPrimary = Color(0xFF0D0D0F),
    secondary = Color(0xFFF97316),
    onSecondary = Color(0xFF0D0D0F),
    background = Color(0xFF0D0D0F),
    onBackground = Color(0xFFFFFFFF),
    surface = Color(0xFF17171A),
    onSurface = Color(0xFFFFFFFF),
    surfaceVariant = Color(0xFF222226),
    onSurfaceVariant = Color(0xFFA1A1AA),
    outline = Color(0x33FFFFFF),
)

@Composable
fun CrustyFinTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = CrustyFinColors,
        content = content,
    )
}
