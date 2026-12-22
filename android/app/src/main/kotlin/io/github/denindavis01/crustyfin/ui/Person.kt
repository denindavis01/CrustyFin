package io.github.denindavis01.crustyfin.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.AppCore
import io.github.denindavis01.crustyfin.R
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.PersonKey
import io.github.denindavis01.crustyfin.core.PersonPage
import io.github.denindavis01.crustyfin.forPeople
import io.github.denindavis01.crustyfin.tr
import io.github.denindavis01.crustyfin.trf
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Someone credited on a title, and what else they worked on. */
class PersonModel(private val core: AppCore, val key: PersonKey, val image: String?) : ViewModel() {
    var page by mutableStateOf<PersonPage?>(null)
        private set
    var problem by mutableStateOf<String?>(null)
        private set
    private var loading: Job? = null

    init {
        load()
        viewModelScope.launch {
            core.events.changes.collect { event ->
                if (event is CoreEvent.ItemChanged && loading?.isActive != true) {
                    core.events.attempt { core.ask { knownPerson(key) }?.let { page = it } }
                }
            }
        }
    }

    fun load() {
        problem = null
        loading?.cancel()
        loading = viewModelScope.launch {
            try {
                page = core.ask { person(key) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                problem = e.forPeople()
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PersonScreen(model: PersonModel) {
    val navigator = LocalNavigator.current
    val page = model.page
    val focus = rememberFocusKeeper(page)
    val titles = page?.titles.orEmpty()
    focus.StaysIn(remember(page) { titles.map { it.id } })
    val about = page?.about.orEmpty()
    val body: @Composable () -> Unit = {
        LazyVerticalGrid(
            GridCells.Adaptive(if (sizes.isTv) sizes.poster else 104.dp),
            Modifier.fillMaxSize(), rememberLazyGridState(),
            PaddingValues(start = sizes.sideMargin, end = sizes.sideMargin, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
            horizontalArrangement = Arrangement.spacedBy(sizes.gap),
        ) {
            item("header", { GridItemSpan(maxLineSpan) }) { PersonHeader(model, focus) }
            if (page == null) {
                item("rest", { GridItemSpan(maxLineSpan) }) {
                    Box(Modifier.fillMaxWidth().height(240.dp)) {
                        val problem = model.problem
                        if (problem == null) Loading() else {
                            Notice(tr("This page didn't load"), problem) {
                                PillButton(
                                    tr("Try again"), model::load, Modifier.keepsFocus(focus, "again", first = true),
                                    R.drawable.ic_refresh_cw, filled = true,
                                )
                            }
                        }
                    }
                }
            }
            itemsIndexed(titles, { _, card -> card.id }) { i, card ->
                // The remote starts at the text above, so that it isn't scrolled away.
                val at = Modifier.keepsFocus(focus, card.id, first = i == 0 && about.isEmpty())
                PosterCard(card, null, at, navigator::open) { navigator.openMenu(it) }
            }
        }
    }
    if (sizes.isTv) {
        CompositionLocalProvider(LocalBringIntoViewSpec provides remember { Pinned { it * 0.24f } }, body)
    } else {
        Box(Modifier.fillMaxSize()) {
            body()
            StatusBarShade()
            RoundButton(R.drawable.ic_arrow_left, tr("Back"), { navigator.back() }, Modifier.statusBarsPadding().padding(8.dp))
        }
    }
}

@Composable
private fun PersonHeader(model: PersonModel, focus: FocusKeeper) {
    val page = model.page
    val about: @Composable () -> Unit = {
        val text = page?.about.orEmpty()
        if (text.isNotEmpty()) LongText(text, 5, Modifier.keepsFocus(focus, "about", first = true))
    }
    // On a phone the button to go back stands above.
    val top = if (sizes.isTv) sizes.topMargin else 64.dp
    Column(Modifier.statusBarsPadding().padding(top = top), Arrangement.spacedBy(14.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(if (sizes.isTv) 24.dp else 16.dp)) {
            val wide = if (sizes.isTv) 124.dp else 104.dp
            Picture(model.image, wide, Modifier.width(wide).aspectRatio(2f / 3f).clip(CardShape), missing = R.drawable.ic_user)
            Column(Modifier.widthIn(max = 640.dp), Arrangement.spacedBy(6.dp)) {
                Label(model.key.name, style = fonts.title, lines = 3)
                page?.born?.let { Label(it, color = colors.textSecondary, lines = 3) }
                if (sizes.isTv) about()
            }
        }
        if (!sizes.isTv) about()
        if (page != null) {
            Row(Modifier.padding(top = 6.dp), Arrangement.spacedBy(10.dp), Alignment.Bottom) {
                Label(tr("Movies & Shows"), style = fonts.section)
                if (page.titles.isNotEmpty()) Label(titleCount(page.titles.size), Modifier.padding(bottom = 2.dp), fonts.small, colors.textMuted)
            }
            if (page.titles.isEmpty()) {
                Label(trf("No other movies or shows with {} on your servers", model.key.name), color = colors.textSecondary, lines = 3)
            }
        }
    }
}
