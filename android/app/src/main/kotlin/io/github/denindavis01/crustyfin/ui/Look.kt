package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.ThemeColors

@Immutable
class Palette(colors: ThemeColors) {
    val isLight = colors.isLight
    val canvas = Color(colors.canvas.toInt())
    val surface = Color(colors.surface.toInt())
    val recessed = Color(colors.recessed.toInt())
    val raised = Color(colors.raised.toInt())
    val placeholder = Color(colors.placeholder.toInt())
    val accent = Color(colors.accent.toInt())
    val onAccent = Color(colors.onAccent.toInt())
    val text = Color(colors.text.toInt())
    val textSecondary = Color(colors.textSecondary.toInt())
    val textMuted = Color(colors.textMuted.toInt())
    val textFaint = Color(colors.textFaint.toInt())
    val border = Color(colors.border.toInt())
    val borderStrong = Color(colors.borderStrong.toInt())
    val pill = Color(colors.pill.toInt())
    val error = Color(colors.error.toInt())
    val success = Color(colors.success.toInt())
}

/**
 * Sizes that differ between a phone in the hand and a TV across the room. [cards] makes cards larger or smaller, and
 * [spotlight] the banner at the top of Home.
 */
@Immutable
class Sizes(val isTv: Boolean, cards: Float = 1f, val spotlight: Float = 1f) {
    /** TVs may cut off the edges of the picture. */
    val sideMargin: Dp = if (isTv) 48.dp else 16.dp
    /** The same for buttons, which keep 3 dp around them for the focus ring. */
    val buttonMargin: Dp = sideMargin - 3.dp
    val topMargin: Dp = if (isTv) 28.dp else 8.dp
    val poster: Dp = (if (isTv) 124.dp else 112.dp) * cards
    val wide: Dp = (if (isTv) 220.dp else 232.dp) * cards

    /** The least a poster in a grid is wide. What is left of a line makes them all a little wider. */
    val gridPoster: Dp = (if (isTv) 124.dp else 104.dp) * cards
    val gap: Dp = if (isTv) 18.dp else 12.dp
    val rowGap: Dp = if (isTv) 24.dp else 22.dp
    val button: Dp = if (isTv) 40.dp else 44.dp
}

@Immutable
class Fonts(isTv: Boolean) {
    private val outfit = FontFamily(
        Font(R.font.outfit_400, FontWeight.Normal),
        Font(R.font.outfit_500, FontWeight.Medium),
        Font(R.font.outfit_600, FontWeight.SemiBold),
        Font(R.font.outfit_700, FontWeight.Bold),
        Font(R.font.outfit_800, FontWeight.ExtraBold),
    )

    private fun style(size: TextUnit, weight: FontWeight, line: Float = 1.25f) =
        TextStyle(fontFamily = outfit, fontSize = size, fontWeight = weight, lineHeight = size * line)

    val display = style(if (isTv) 38.sp else 32.sp, FontWeight.ExtraBold, 1.05f)
    val title = style(if (isTv) 24.sp else 24.sp, FontWeight.Bold)
    val section = style(18.sp, FontWeight.Bold)
    val label = style(14.sp, FontWeight.SemiBold)
    val body = style(14.sp, FontWeight.Normal, 1.45f)
    val small = style(12.sp, FontWeight.Medium)

    val material = Typography().run {
        val family: TextStyle.() -> TextStyle = { copy(fontFamily = outfit) }
        copy(
            headlineSmall = headlineSmall.family(), titleLarge = titleLarge.family(), titleMedium = titleMedium.family(),
            bodyLarge = bodyLarge.family(), bodyMedium = bodyMedium.family(), bodySmall = bodySmall.family(),
            labelLarge = labelLarge.family(), labelMedium = labelMedium.family(), labelSmall = labelSmall.family(),
        )
    }
}

val LocalPalette = staticCompositionLocalOf<Palette> { error("No palette") }
val LocalSizes = compositionLocalOf { Sizes(isTv = false) }
val LocalFonts = staticCompositionLocalOf<Fonts> { error("No fonts") }

/** Short names for what every screen reads. */
val colors: Palette @Composable get() = LocalPalette.current
val sizes: Sizes @Composable get() = LocalSizes.current
val fonts: Fonts @Composable get() = LocalFonts.current

@Composable
fun Look(palette: Palette, isTv: Boolean, cards: Float = 1f, spotlight: Float = 1f, content: @Composable () -> Unit) {
    val fonts = remember(isTv) { Fonts(isTv) }
    // For Material's own parts: text fields, switches, progress circles.
    val base = if (palette.isLight) lightColorScheme() else darkColorScheme()
    val material = base.copy(
        primary = palette.accent, onPrimary = palette.onAccent,
        background = palette.canvas, onBackground = palette.text,
        surface = palette.surface, onSurface = palette.text, onSurfaceVariant = palette.textSecondary,
        surfaceContainerHighest = palette.recessed,
        outline = palette.borderStrong, outlineVariant = palette.border, error = palette.error,
    )
    MaterialTheme(material, typography = fonts.material) {
        CompositionLocalProvider(
            LocalPalette provides palette,
            LocalSizes provides remember(isTv, cards, spotlight) { Sizes(isTv, cards, spotlight) },
            LocalFonts provides fonts,
            LocalTextSelectionColors provides TextSelectionColors(palette.accent, palette.textFaint),
            content = content,
        )
    }
}
