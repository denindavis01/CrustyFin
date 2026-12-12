package com.crustyfin.mobile

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage

@Composable
fun CrustyFinApp(model: AppViewModel) {
    val snackbarHostState = remember { SnackbarHostState() }
    LaunchedEffect(model.errorMessage) {
        model.errorMessage?.let {
            snackbarHostState.showSnackbar(it)
            model.clearError()
        }
    }
    BackHandler(enabled = model.canGoBack) {
        model.back()
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbarHostState) },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
        ) {
            when {
                model.startupLoading -> LoadingScreen("Restoring your session")
                model.session == null -> LoginScreen(model)
                else -> when (val screen = model.currentScreen) {
                    Screen.Home -> HomeScreen(model)
                    is Screen.Library -> LibraryScreen(model, screen.library)
                    is Screen.Details -> DetailsScreen(model, screen.item)
                    is Screen.Player -> PlayerScreen(model, screen.playback)
                }
            }
        }
    }
}

@Composable
fun LoadingScreen(label: String) {
    Column(
        modifier = Modifier.fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        CircularProgressIndicator()
        Spacer(Modifier.height(16.dp))
        Text(label, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun LoginScreen(model: AppViewModel) {
    var serverUrl by remember { mutableStateOf("") }
    var username by remember { mutableStateOf("") }
    val passwordState = rememberTextFieldState()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            "CrustyFin",
            style = MaterialTheme.typography.displaySmall,
            fontWeight = FontWeight.Black,
            color = MaterialTheme.colorScheme.primary,
        )
        Text(
            "Native Jellyfin for Android",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp, bottom = 28.dp),
        )
        OutlinedTextField(
            value = serverUrl,
            onValueChange = { serverUrl = it },
            label = { Text("Server URL") },
            placeholder = { Text("http://192.168.1.10:8096") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = username,
            onValueChange = { username = it },
            label = { Text("Username") },
            singleLine = true,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 12.dp),
        )
        OutlinedSecureTextField(
            state = passwordState,
            label = { Text("Password") },
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 12.dp),
        )
        Button(
            onClick = { model.login(serverUrl, username, passwordState.text.toString()) },
            enabled = serverUrl.isNotBlank() && username.isNotBlank() && !model.loginLoading,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 20.dp),
        ) {
            Text(if (model.loginLoading) "Connecting" else "Sign in")
        }
    }
}

@Composable
fun HomeScreen(model: AppViewModel) {
    val currentHome = model.home
    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp, vertical = 14.dp),
        ) {
            Column(Modifier.weight(1f)) {
                Text(
                    "CrustyFin",
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Black,
                    color = MaterialTheme.colorScheme.primary,
                )
                Text(
                    model.session?.serverName ?: model.session?.serverUrl.orEmpty(),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            TextButton(onClick = model::refreshHome) { Text("Refresh") }
            TextButton(onClick = model::logout) { Text("Sign out") }
        }
        OutlinedTextField(
            value = model.searchQuery,
            onValueChange = model::updateSearch,
            placeholder = { Text("Search your Jellyfin library") },
            singleLine = true,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp),
        )

        if (model.searchQuery.isNotBlank()) {
            SearchResults(model)
        } else if (currentHome == null || model.homeLoading) {
            LoadingScreen("Loading your library")
        } else {
            LazyColumn(
                contentPadding = PaddingValues(vertical = 18.dp),
                verticalArrangement = Arrangement.spacedBy(22.dp),
            ) {
                if (currentHome.resume.isNotEmpty()) {
                    item {
                        MediaRow("Continue watching", currentHome.resume, model::openDetails)
                    }
                }
                if (currentHome.nextUp.isNotEmpty()) {
                    item {
                        MediaRow("Next up", currentHome.nextUp, model::openDetails)
                    }
                }
                item {
                    LibraryRow(currentHome.libraries, model::openLibrary)
                }
                currentHome.latest.forEach { section ->
                    item(key = "latest-${section.libraryId}") {
                        MediaRow("Latest in ${section.libraryName}", section.items, model::openDetails)
                    }
                }
            }
        }
    }
}

@Composable
fun SearchResults(model: AppViewModel) {
    if (model.searchLoading) {
        LoadingScreen("Searching")
        return
    }
    if (model.searchResults.isEmpty()) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text("No results", color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        return
    }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(132.dp),
        contentPadding = PaddingValues(20.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        items(model.searchResults, key = { it.id }) { item ->
            MediaCard(item = item, width = null, onClick = { model.openDetails(item) })
        }
    }
}

@Composable
fun LibraryRow(libraries: List<LibraryView>, onOpen: (LibraryView) -> Unit) {
    Column {
        SectionTitle("Libraries")
        LazyRow(
            contentPadding = PaddingValues(horizontal = 20.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(libraries, key = { it.id }) { library ->
                Card(
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant),
                    modifier = Modifier
                        .width(150.dp)
                        .clickable { onOpen(library) },
                ) {
                    Column(Modifier.padding(16.dp)) {
                        Text(
                            library.name,
                            fontWeight = FontWeight.Bold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            library.collectionType?.replaceFirstChar { it.uppercase() } ?: "Media",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 4.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun MediaRow(title: String, items: List<MediaItem>, onOpen: (MediaItem) -> Unit) {
    Column {
        SectionTitle(title)
        LazyRow(
            contentPadding = PaddingValues(horizontal = 20.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(items, key = { it.id }) { item ->
                MediaCard(item = item, width = 142.dp, onClick = { onOpen(item) })
            }
        }
    }
}

@Composable
fun SectionTitle(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.titleLarge,
        fontWeight = FontWeight.ExtraBold,
        modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
    )
}

@Composable
fun MediaCard(item: MediaItem, width: androidx.compose.ui.unit.Dp?, onClick: () -> Unit) {
    val wide = item.mediaType == "Episode" || item.mediaType == "Video"
    Column(
        modifier = Modifier
            .then(if (width != null) Modifier.width(width) else Modifier.fillMaxWidth())
            .clip(RoundedCornerShape(18.dp))
            .background(MaterialTheme.colorScheme.surface)
            .clickable(onClick = onClick),
    ) {
        Box {
            AsyncImage(
                model = item.imageUrl,
                contentDescription = item.title,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(if (wide) 16f / 9f else 2f / 3f)
                    .background(MaterialTheme.colorScheme.surfaceVariant),
            )
            item.progress?.let { progress ->
                LinearProgressIndicator(
                    progress = { progress },
                    color = MaterialTheme.colorScheme.primary,
                    trackColor = Color.Black.copy(alpha = 0.55f),
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(4.dp)
                        .align(Alignment.BottomCenter),
                )
            }
        }
        Column(Modifier.padding(10.dp)) {
            Text(
                item.displayTitle,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                listOfNotNull(
                    item.year.takeIf { it > 0 }?.toString(),
                    item.resolution.takeIf { it.isNotBlank() },
                    item.officialRating?.takeIf { it.isNotBlank() },
                ).joinToString("  •  ").ifBlank { item.mediaType ?: "Media" },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 3.dp),
            )
        }
    }
}

@Composable
fun LibraryScreen(model: AppViewModel, library: LibraryView) {
    Column(Modifier.fillMaxSize()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 10.dp),
        ) {
            TextButton(onClick = model::back) { Text("Back") }
            Text(
                library.name,
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.ExtraBold,
                modifier = Modifier.padding(start = 6.dp),
            )
        }
        if (model.libraryLoading) {
            LoadingScreen("Loading ${library.name}")
        } else {
            LazyVerticalGrid(
                columns = GridCells.Adaptive(132.dp),
                contentPadding = PaddingValues(20.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                items(model.libraryItems, key = { it.id }) { item ->
                    MediaCard(item = item, width = null, onClick = { model.openDetails(item) })
                }
            }
        }
    }
}

@Composable
fun DetailsScreen(model: AppViewModel, routeItem: MediaItem) {
    val current = model.detailsById[routeItem.id]
    if (model.detailsLoadingFor == routeItem.id || current == null) {
        LoadingScreen("Loading title")
        return
    }
    val item = current.item
    var selectedSeasonId by remember(item.id) { mutableStateOf<String?>(null) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 28.dp),
    ) {
        item {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(260.dp),
            ) {
                AsyncImage(
                    model = item.backdropUrl.ifBlank { item.imageUrl },
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
                Box(
                    Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                listOf(Color.Black.copy(alpha = 0.15f), MaterialTheme.colorScheme.background),
                            ),
                        ),
                )
                TextButton(onClick = model::back, modifier = Modifier.padding(8.dp)) {
                    Text("Back", color = Color.White)
                }
                Column(
                    modifier = Modifier
                        .align(Alignment.BottomStart)
                        .padding(20.dp),
                ) {
                    Text(
                        item.displayTitle,
                        style = MaterialTheme.typography.displaySmall,
                        fontWeight = FontWeight.Black,
                        color = Color.White,
                    )
                    if (item.title != item.displayTitle) {
                        Text(
                            item.title,
                            style = MaterialTheme.typography.titleMedium,
                            color = Color.White.copy(alpha = 0.8f),
                        )
                    }
                }
            }
        }
        item {
            Column(Modifier.padding(horizontal = 20.dp)) {
                Text(
                    listOfNotNull(
                        item.year.takeIf { it > 0 }?.toString(),
                        item.officialRating,
                        item.resolution.takeIf { it.isNotBlank() },
                        item.audioCodec.takeIf { it.isNotBlank() },
                        item.durationMinutes.takeIf { it > 0 }?.let { "$it min" },
                    ).joinToString("  •  "),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.padding(top = 16.dp),
                ) {
                    if (item.isPlayable) {
                        Button(
                            onClick = { model.play(item) },
                            enabled = model.playbackLoadingFor == null,
                        ) {
                            Text(if (model.playbackLoadingFor == item.id) "Preparing" else "Play")
                        }
                    }
                    OutlinedButton(onClick = { model.toggleFavorite(item) }) {
                        Text(if (item.isFavorite == true) "Unfavorite" else "Favorite")
                    }
                    OutlinedButton(onClick = { model.togglePlayed(item) }) {
                        Text(if (item.isPlayed == true) "Mark unplayed" else "Mark played")
                    }
                }
                if (item.overview.isNotBlank()) {
                    Text(
                        item.overview,
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 18.dp),
                    )
                }
                if (item.genres.isNotEmpty()) {
                    Text(
                        item.genres.joinToString("  •  "),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.padding(top = 12.dp),
                    )
                }
            }
        }
        if (current.seasons.isNotEmpty()) {
            item {
                SectionTitle("Seasons")
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 20.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    items(current.seasons, key = { it.id }) { season ->
                        OutlinedButton(
                            onClick = {
                                selectedSeasonId = season.id
                                model.loadSeasonEpisodes(season)
                            },
                        ) {
                            Text(season.name)
                        }
                    }
                }
            }
            if (selectedSeasonId != null) {
                if (model.episodesLoading) {
                    item {
                        CircularProgressIndicator(Modifier.padding(24.dp))
                    }
                } else {
                    items(model.seasonEpisodes, key = { it.id }) { episode ->
                        EpisodeRow(episode, model)
                    }
                }
            }
        }
        if (current.children.isNotEmpty()) {
            item {
                SectionTitle(if (item.mediaType == "MusicAlbum") "Tracks" else "Items")
            }
            items(current.children, key = { it.id }) { child ->
                EpisodeRow(child, model)
            }
        }
    }
}

@Composable
fun EpisodeRow(item: MediaItem, model: AppViewModel) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 5.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surface)
            .clickable { model.play(item) }
            .padding(10.dp),
    ) {
        AsyncImage(
            model = item.imageUrl,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier
                .size(width = 112.dp, height = 64.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(MaterialTheme.colorScheme.surfaceVariant),
        )
        Column(
            Modifier
                .weight(1f)
                .padding(start = 12.dp),
        ) {
            Text(
                item.title,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                listOfNotNull(
                    item.episodeNumber?.let { "Episode $it" },
                    item.durationMinutes.takeIf { it > 0 }?.let { "$it min" },
                    item.resolution.takeIf { it.isNotBlank() },
                ).joinToString("  •  "),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Text(
            if (model.playbackLoadingFor == item.id) "Loading" else "Play",
            color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(horizontal = 8.dp),
        )
    }
}
