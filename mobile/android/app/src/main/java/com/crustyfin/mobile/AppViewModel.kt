package com.crustyfin.mobile

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

sealed interface Screen {
    data object Home : Screen
    data class Library(val library: LibraryView) : Screen
    data class Details(val item: MediaItem) : Screen
    data class Player(val playback: PlaybackResponse) : Screen
}

class AppViewModel(application: Application) : AndroidViewModel(application) {
    private val repository = MobileRepository(application)
    private val sessionStore = SessionStore(application)

    private val screens = mutableStateListOf<Screen>(Screen.Home)
    val currentScreen: Screen
        get() = screens.last()
    val canGoBack: Boolean
        get() = screens.size > 1

    var startupLoading by mutableStateOf(true)
        private set
    var session by mutableStateOf<Session?>(null)
        private set
    var home by mutableStateOf<HomeResponse?>(null)
        private set
    var homeLoading by mutableStateOf(false)
        private set
    var libraryItems by mutableStateOf<List<MediaItem>>(emptyList())
        private set
    var libraryLoading by mutableStateOf(false)
        private set
    var detailsById by mutableStateOf<Map<String, DetailsResponse>>(emptyMap())
        private set
    var detailsLoadingFor by mutableStateOf<String?>(null)
        private set
    var seasonEpisodes by mutableStateOf<List<MediaItem>>(emptyList())
        private set
    var episodesLoading by mutableStateOf(false)
        private set
    var searchQuery by mutableStateOf("")
        private set
    var searchResults by mutableStateOf<List<MediaItem>>(emptyList())
        private set
    var searchLoading by mutableStateOf(false)
        private set
    var loginLoading by mutableStateOf(false)
        private set
    var playbackLoadingFor by mutableStateOf<String?>(null)
        private set
    var errorMessage by mutableStateOf<String?>(null)
        private set

    private var searchJob: Job? = null

    init {
        restoreSavedSession()
    }

    private fun reportError(error: Throwable) {
        errorMessage = error.message ?: "Something went wrong"
    }

    fun clearError() {
        errorMessage = null
    }

    private fun restoreSavedSession() {
        viewModelScope.launch {
            val saved = sessionStore.load()
            if (saved == null) {
                startupLoading = false
                return@launch
            }
            runCatching { repository.restoreSession(saved) }
                .onSuccess {
                    session = it
                    sessionStore.save(it)
                    refreshHome()
                }
                .onFailure {
                    sessionStore.clear()
                    reportError(it)
                }
            startupLoading = false
        }
    }

    fun login(serverUrl: String, username: String, password: String) {
        if (loginLoading) return
        loginLoading = true
        viewModelScope.launch {
            runCatching { repository.login(serverUrl, username, password) }
                .onSuccess {
                    session = it
                    sessionStore.save(it)
                    refreshHome()
                }
                .onFailure(::reportError)
            loginLoading = false
        }
    }

    fun logout() {
        viewModelScope.launch {
            runCatching { repository.logout() }
            sessionStore.clear()
            session = null
            home = null
            detailsById = emptyMap()
            libraryItems = emptyList()
            searchResults = emptyList()
            searchQuery = ""
            while (screens.size > 1) screens.removeAt(screens.lastIndex)
        }
    }

    fun refreshHome() {
        if (session == null) return
        homeLoading = true
        viewModelScope.launch {
            runCatching { repository.home() }
                .onSuccess { home = it }
                .onFailure(::reportError)
            homeLoading = false
        }
    }

    fun openLibrary(library: LibraryView) {
        screens += Screen.Library(library)
        libraryItems = emptyList()
        libraryLoading = true
        viewModelScope.launch {
            runCatching { repository.library(library) }
                .onSuccess { libraryItems = it.items }
                .onFailure(::reportError)
            libraryLoading = false
        }
    }

    fun openDetails(item: MediaItem) {
        screens += Screen.Details(item)
        loadDetails(item.id)
    }

    fun loadDetails(itemId: String) {
        seasonEpisodes = emptyList()
        detailsLoadingFor = itemId
        viewModelScope.launch {
            runCatching { repository.details(itemId) }
                .onSuccess { detailsById = detailsById + (itemId to it) }
                .onFailure(::reportError)
            if (detailsLoadingFor == itemId) detailsLoadingFor = null
        }
    }

    fun loadSeasonEpisodes(season: SeasonItem) {
        episodesLoading = true
        viewModelScope.launch {
            runCatching { repository.seasonEpisodes(season.seriesId, season.id) }
                .onSuccess { seasonEpisodes = it.items }
                .onFailure(::reportError)
            episodesLoading = false
        }
    }

    fun play(item: MediaItem) {
        if (playbackLoadingFor != null) return
        playbackLoadingFor = item.id
        viewModelScope.launch {
            runCatching { repository.playback(item.id) }
                .onSuccess { screens += Screen.Player(it) }
                .onFailure(::reportError)
            playbackLoadingFor = null
        }
    }

    fun reportPlayback(playback: PlaybackResponse, event: String, positionSeconds: Double, paused: Boolean) {
        viewModelScope.launch {
            runCatching { repository.reportPlayback(playback, event, positionSeconds, paused) }
        }
    }

    fun toggleFavorite(item: MediaItem) {
        viewModelScope.launch {
            runCatching {
                repository.setFavorite(item.id, item.isFavorite != true)
                repository.details(item.id)
            }.onSuccess { detailsById = detailsById + (item.id to it) }
                .onFailure(::reportError)
        }
    }

    fun togglePlayed(item: MediaItem) {
        viewModelScope.launch {
            runCatching {
                repository.markPlayed(item.id, item.isPlayed != true)
                repository.details(item.id)
            }.onSuccess { detailsById = detailsById + (item.id to it) }
                .onFailure(::reportError)
        }
    }

    fun updateSearch(query: String) {
        searchQuery = query
        searchJob?.cancel()
        if (query.isBlank()) {
            searchResults = emptyList()
            searchLoading = false
            return
        }
        searchLoading = true
        searchJob = viewModelScope.launch {
            delay(350)
            runCatching { repository.search(query) }
                .onSuccess {
                    if (searchQuery == query) searchResults = it.items
                }
                .onFailure {
                    if (searchQuery == query) reportError(it)
                }
            if (searchQuery == query) searchLoading = false
        }
    }

    fun back() {
        if (screens.size > 1) {
            screens.removeAt(screens.lastIndex)
        }
    }
}
