package io.github.denindavis01.crustyfin

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * The app's texts in its language, by the English they are written in here. They come from the core,
 * whose French is shared with the desktop app. What shows them is drawn again when they change.
 */
object Texts {
    var inUse by mutableStateOf(emptyMap<String, String>())
}

/** [english] in the app's language. A test in the core looks for these calls, so it must be a plain text. */
fun tr(english: String): String = Texts.inUse[english] ?: english

/** The same with each `{}` replaced by the next of [parts]. */
fun trf(english: String, vararg parts: Any): String {
    val pieces = tr(english).split("{}")
    return pieces.withIndex().joinToString("") { (i, piece) -> if (i == 0) piece else "${parts.getOrElse(i - 1) { "" }}$piece" }
}
