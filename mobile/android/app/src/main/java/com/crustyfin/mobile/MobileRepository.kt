package com.crustyfin.mobile

import android.content.Context
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

class MobileRepository(private val context: Context) {
    private val json = Json {
        ignoreUnknownKeys = true
        coerceInputValues = true
        encodeDefaults = true
    }
    private val initializeMutex = Mutex()
    private var initialized = false

    private fun rawCall(request: JsonObject): JsonObject {
        val raw = CoreBridge.call(request.toString())
        val envelope = json.parseToJsonElement(raw).jsonObject
        if (envelope["ok"]?.jsonPrimitive?.boolean != true) {
            val message = envelope["error"]?.jsonPrimitive?.content ?: "CrustyFin core request failed"
            throw IOException(message)
        }
        return envelope["data"]?.jsonObject ?: JsonObject(emptyMap())
    }

    private suspend fun ensureInitialized() {
        if (initialized) return
        initializeMutex.withLock {
            if (!initialized) {
                rawCall(buildJsonObject {
                    put("command", "initialize")
                    put("cacheDir", context.filesDir.resolve("core").absolutePath)
                })
                initialized = true
            }
        }
    }

    private suspend fun call(command: String, fields: JsonObjectBuilder.() -> Unit = {}): JsonObject = withContext(Dispatchers.IO) {
        ensureInitialized()
        rawCall(buildJsonObject {
            put("command", command)
            fields()
        })
    }

    private inline fun <reified T> decode(data: JsonObject): T = json.decodeFromJsonElement(data)

    private fun JsonObjectBuilder.putIfNotNull(key: String, value: String?) {
        if (value != null) put(key, value)
    }

    suspend fun login(serverUrl: String, username: String, password: String): Session = decode(
        call("login") {
            put("serverUrl", serverUrl)
            put("username", username)
            put("password", password)
        }
    )

    suspend fun restoreSession(session: Session): Session = decode(
        call("restoreSession") {
            put("serverUrl", session.serverUrl)
            put("userId", session.userId)
            put("username", session.username)
            put("token", session.token)
            putIfNotNull("serverName", session.serverName)
            putIfNotNull("serverId", session.serverId)
            putIfNotNull("primaryImageTag", session.primaryImageTag)
            putIfNotNull("localUrl", session.localUrl)
            putIfNotNull("remoteUrl", session.remoteUrl)
        }
    )

    suspend fun logout() {
        call("logout")
    }

    suspend fun home(): HomeResponse = decode(call("home"))

    suspend fun library(view: LibraryView): ItemsResponse = decode(
        call("library") {
            put("parentId", view.id)
            put("collectionType", view.collectionType ?: "")
            put("limit", 300)
        }
    )

    suspend fun search(query: String): ItemsResponse = decode(
        call("search") {
            put("query", query)
            put("limit", 100)
        }
    )

    suspend fun details(itemId: String): DetailsResponse = decode(
        call("details") {
            put("itemId", itemId)
        }
    )

    suspend fun seasonEpisodes(seriesId: String, seasonId: String): ItemsResponse = decode(
        call("seasonEpisodes") {
            put("seriesId", seriesId)
            put("seasonId", seasonId)
        }
    )

    suspend fun playback(itemId: String): PlaybackResponse = decode(
        call("playback") {
            put("itemId", itemId)
        }
    )

    suspend fun reportPlayback(
        playback: PlaybackResponse,
        event: String,
        positionSeconds: Double,
        paused: Boolean,
    ) {
        call("reportPlayback") {
            put("itemId", playback.item.id)
            putIfNotNull("mediaSourceId", playback.mediaSourceId)
            putIfNotNull("playSessionId", playback.playSessionId)
            put("event", event)
            put("positionSeconds", positionSeconds)
            put("paused", paused)
        }
    }

    suspend fun setFavorite(itemId: String, favorite: Boolean) {
        call("setFavorite") {
            put("itemId", itemId)
            put("favorite", favorite)
        }
    }

    suspend fun markPlayed(itemId: String, played: Boolean) {
        call("markPlayed") {
            put("itemId", itemId)
            put("played", played)
        }
    }
}
