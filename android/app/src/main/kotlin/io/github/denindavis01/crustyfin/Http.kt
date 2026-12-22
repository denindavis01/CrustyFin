package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.CrustyCoreInterface
import java.io.IOException
import java.util.concurrent.TimeUnit
import okhttp3.HttpUrl
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Response

private const val MAX_HOPS = 6
private val TOKEN_KEYS = setOf("api_key", "apikey", "access_token", "token")

/**
 * The way out for pictures and video. The core decides for each address, redirects included, whether
 * it may be asked and with which sign-in, so a token never goes in an address or to another server.
 */
private class Guard(private val core: () -> CrustyCoreInterface?) : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val first = request.url.toString()
        var url = first
        repeat(MAX_HOPS) { hop ->
            val open = core() ?: throw IOException("The app is still starting")
            val out = open.outgoing(url, if (hop == 0) null else first)
                ?: throw IOException("${request.url.host} may not be asked for this")
            val response = chain.proceed(
                request.newBuilder().url(out.url).removeHeader("Authorization").apply {
                    out.authorization?.let { header("Authorization", it) }
                }.build()
            )
            val next = if (response.isRedirect) response.header("Location")?.let(response.request.url::resolve) else null
            if (next == null) return response
            response.close()
            url = next.toString()
        }
        throw IOException("Too many redirects")
    }
}

private fun HttpUrl.hasToken() = queryParameterNames.any { it.lowercase() in TOKEN_KEYS }

fun httpClient(core: () -> CrustyCoreInterface?): OkHttpClient = OkHttpClient.Builder()
    .connectTimeout(10, TimeUnit.SECONDS)
    .followRedirects(false)
    .followSslRedirects(false)
    .addInterceptor(Guard(core))
    .addInterceptor { chain ->
        val agent = "CrustyFin/${BuildConfig.VERSION_NAME}"
        chain.proceed(chain.request().newBuilder().header("User-Agent", agent).build())
    }
    .apply {
        // Test builds stop at the last moment if a token was left in an address after all.
        if (BuildConfig.TEST_SERVERS.isNotEmpty()) {
            addNetworkInterceptor { chain ->
                check(!chain.request().url.hasToken()) { "A sign-in token is in an address" }
                chain.proceed(chain.request())
            }
        }
    }
    .build()
