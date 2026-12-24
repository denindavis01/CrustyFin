package io.github.denindavis01.crustyfin

import android.content.Context
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.memory.MemoryCache
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import coil3.request.CachePolicy
import coil3.request.ImageRequest
import coil3.request.allowRgb565
import coil3.request.crossfade
import okhttp3.OkHttpClient
import okio.Path.Companion.toOkioPath

private const val DISK_BYTES = 200L * 1024 * 1024
private const val MEMORY_BYTES = 48L * 1024 * 1024
private val WIDTHS = intArrayOf(160, 240, 320, 480, 640, 960, 1280, 1920)
private val MAX_WIDTH = Regex("(?<=[?&]maxWidth=)\\d+")

fun imageLoader(context: PlatformContext, http: OkHttpClient): ImageLoader = ImageLoader.Builder(context)
    .components { add(OkHttpNetworkFetcherFactory(callFactory = { http })) }
    .memoryCache { MemoryCache.Builder().maxSizeBytes(MEMORY_BYTES).build() }
    .diskCache {
        DiskCache.Builder()
            .directory(context.cacheDir.resolve("pictures").toOkioPath())
            .maxSizeBytes(DISK_BYTES)
            .build()
    }
    .allowRgb565(true)
    .crossfade(150)
    .build()

/**
 * Fetches pictures that will be needed soon. They only wait on the disk, so those on screen keep their place in
 * memory.
 */
fun Context.fetchAhead(vararg urls: String?) = urls.filterNotNull().forEach {
    SingletonImageLoader.get(this).enqueue(ImageRequest.Builder(this).data(it).size(16).memoryCachePolicy(CachePolicy.DISABLED).build())
}

/**
 * Asks the server for a picture no wider than it will be shown. A few fixed widths let screens share
 * what is already cached.
 */
fun String.atWidth(pixels: Int): String {
    val width = WIDTHS.firstOrNull { it >= pixels } ?: WIDTHS.last()
    return MAX_WIDTH.replace(this) { minOf(it.value.toIntOrNull() ?: width, width).toString() }
}
