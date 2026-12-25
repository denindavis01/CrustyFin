package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.SearchResults
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

private const val MOST_RESULTS = 120
private const val TYPING_PAUSE = 180L

class SearchModel(private val core: AppCore) : ViewModel() {
    var query by mutableStateOf("")
    var results by mutableStateOf<SearchResults?>(null)
        private set

    init {
        viewModelScope.launch {
            snapshotFlow { query.trim() }.collectLatest { words ->
                if (words.isEmpty()) {
                    results = null
                    return@collectLatest
                }
                delay(TYPING_PAUSE)
                // Libraries still loading can add to what is found.
                core.events.keepLoaded({ it != CoreEvent.SessionExpired }) {
                    core.events.attempt { results = core.ask { search(words, MOST_RESULTS.toUInt()) } }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SearchScreen(model: SearchModel) {
    val navigator = LocalNavigator.current
    val results = model.results
    val focus = rememberFocusKeeper(results)
    val keyboard = LocalSoftwareKeyboardController.current
    val first = remember { FocusRequester() }
    Column(Modifier.fillMaxSize().statusBarsPadding().padding(top = sizes.topMargin)) {
        Field(
            tr("Search movies and shows"), model.query, { model.query = it },
            Modifier.padding(horizontal = sizes.sideMargin).fillMaxWidth().keepsFocus(focus, "field", first = true),
            icon = R.drawable.ic_search, action = ImeAction.Search,
        ) { keyboard?.hide() }
        when {
            results == null -> {}
            results.cards.isEmpty() && results.loading -> Notice(tr("Still loading"), tr("Your libraries are still loading. Results show up as they arrive."))
            results.cards.isEmpty() -> Notice(tr("Nothing found"), trf("No title or genre contains “{}”.", model.query.trim()))
            else -> {
                val note = if (results.loading) tr("Still loading, so more may turn up") else null
                note?.let { Label(it, Modifier.padding(horizontal = sizes.sideMargin, vertical = 8.dp), fonts.small, colors.textMuted) }
                focus.StaysIn(remember(results) { results.cards.map { it.id } })
                LazyVerticalGrid(
                    GridCells.Adaptive(sizes.gridPoster),
                    Modifier.fillMaxSize().downTo(first),
                    contentPadding = PaddingValues(horizontal = sizes.sideMargin, vertical = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(18.dp),
                    horizontalArrangement = Arrangement.spacedBy(sizes.gap),
                    cacheWindow = Ahead,
                ) {
                    itemsIndexed(results.cards, { _, card -> card.id }) { i, card ->
                        val at = if (i == 0) Modifier.focusRequester(first) else Modifier
                        PosterCard(card, null, at.keepsFocus(focus, card.id), navigator::open) { navigator.openMenu(it) }
                    }
                }
            }
        }
    }
}

/** A line of text to fill in. [onDone] is the keyboard's own button. */
@Composable
fun Field(
    label: String,
    value: String,
    onChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    icon: Int? = null,
    type: KeyboardType = KeyboardType.Text,
    action: ImeAction = ImeAction.Next,
    onDone: (() -> Unit)? = null,
) = OutlinedTextField(
    value, onChange, modifier.leftWithArrows(),
    label = { Label(label, style = fonts.small, color = colors.textMuted) },
    leadingIcon = icon?.let { { Glyph(it, colors.textMuted) } },
    singleLine = true,
    textStyle = fonts.body.copy(color = colors.text),
    shape = CardShape,
    visualTransformation = if (type == KeyboardType.Password) PasswordVisualTransformation() else VisualTransformation.None,
    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = type, imeAction = action),
    keyboardActions = if (onDone == null) KeyboardActions.Default else KeyboardActions { onDone() },
    colors = OutlinedTextFieldDefaults.colors(
        focusedContainerColor = colors.recessed, unfocusedContainerColor = colors.recessed, unfocusedBorderColor = colors.border,
    ),
)
