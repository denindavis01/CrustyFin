package io.github.denindavis01.crustyfin

import android.content.Context
import android.os.Environment
import android.os.storage.StorageManager

/** A storage of this device where downloads can be kept, and the bytes that are free on it. */
data class Place(val folder: String, val name: String, val free: Long)

/** The device's own storage first, then its cards and drives. None of them needs a permission. */
fun Context.downloadPlaces(): List<Place> {
    val volumes = getSystemService(StorageManager::class.java)
    val there = getExternalFilesDirs("downloads").filterNotNull()
        .filter { Environment.getExternalStorageState(it) == Environment.MEDIA_MOUNTED }
    // Without any the core keeps them with the app itself.
    return there.ifEmpty { listOf(filesDir.resolve("downloads")) }.mapIndexed { i, folder ->
        val volume = volumes?.getStorageVolume(folder)
        val name = if (i == 0 || volume == null) tr("This device") else volume.getDescription(this)?.ifBlank { null } ?: volume.uuid?.ifBlank { null } ?: folder.path
        Place(folder.path, name, folder.usableSpace)
    }
}
