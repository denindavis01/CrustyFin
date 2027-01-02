package io.github.denindavis01.crustyfin

import androidx.compose.runtime.snapshots.Snapshot
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.Details
import io.github.denindavis01.crustyfin.core.Episode
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.HomeSectionChoice
import io.github.denindavis01.crustyfin.core.HomeSettings
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.core.LibraryChoice
import io.github.denindavis01.crustyfin.core.LibraryPart
import io.github.denindavis01.crustyfin.core.LibraryQuery
import io.github.denindavis01.crustyfin.core.NoHandle
import io.github.denindavis01.crustyfin.core.PersonKey
import io.github.denindavis01.crustyfin.core.PublicUser
import io.github.denindavis01.crustyfin.core.QuickConnect
import io.github.denindavis01.crustyfin.core.SearchResults
import io.github.denindavis01.crustyfin.core.NextEpisode
import io.github.denindavis01.crustyfin.core.Season
import io.github.denindavis01.crustyfin.core.SortBy
import io.github.denindavis01.crustyfin.core.Upcoming
import io.github.denindavis01.crustyfin.core.WatchFilter
import io.github.denindavis01.crustyfin.ui.AppModel
import io.github.denindavis01.crustyfin.ui.DetailsModel
import io.github.denindavis01.crustyfin.ui.LibraryModel
import io.github.denindavis01.crustyfin.ui.PersonModel
import io.github.denindavis01.crustyfin.ui.SearchModel
import io.github.denindavis01.crustyfin.ui.SignInModel
import io.github.denindavis01.crustyfin.ui.SignInStep
import io.github.denindavis01.crustyfin.ui.moved
import io.github.denindavis01.crustyfin.ui.turned
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ModelTest {
    private val main = StandardTestDispatcher()
    private val made = mutableListOf<ViewModel>()

    @Before fun before() = Dispatchers.setMain(main)

    @After fun after() = Dispatchers.resetMain()

    /** Runs a test and ends its models, which otherwise listen for changes forever. */
    private fun check(what: suspend TestScope.() -> Unit) = runTest(main) {
        try {
            what()
        } finally {
            made.forEach { it.viewModelScope.cancel() }
        }
    }

    private fun TestScope.app(core: FakeCore) = AppCore(core, core.events, backgroundScope, main)

    private fun <T : ViewModel> T.used() = also { made += it }

    private fun AppEvents.message() = messages.tryReceive().getOrNull()

    // Events

    @Test fun `many changes during a load lead to one more`() = check {
        val events = AppEvents()
        var loads = 0
        backgroundScope.launch {
            events.keepLoaded({ it == CoreEvent.LibraryChanged }) {
                loads++
                delay(100)
            }
        }
        runCurrent()
        assertEquals(1, loads)
        repeat(20) { events.onEvent(CoreEvent.LibraryChanged) }
        events.onEvent(CoreEvent.ServersChanged)
        advanceTimeBy(1_000)
        assertEquals(2, loads)
        events.onEvent(CoreEvent.ServersChanged)
        advanceTimeBy(1_000)
        assertEquals(2, loads)
    }

    @Test fun `a change outlives its screen and its failure is shown`() = check {
        val gate = CompletableDeferred<Unit>()
        val core = object : FakeCore() {
            override suspend fun setFavorite(item: ItemKey, favorite: Boolean) {
                gate.await()
                throw failure("The server said no")
            }
        }
        val model = DetailsModel(app(core), key("m1"), SavedStateHandle()).used()
        runCurrent()
        model.setFavorite(true)
        runCurrent()
        model.viewModelScope.cancel()
        gate.complete(Unit)
        runCurrent()
        val said = core.events.message()
        assertEquals("The server said no", said?.text)
        assertTrue(said!!.isError)
    }

    // Library

    @Test fun `a library loads only the parts that are shown`() = check {
        val asked = mutableListOf<UInt>()
        val core = object : FakeCore(movies = 500) {
            override suspend fun library(query: LibraryQuery, offset: UInt, limit: UInt): LibraryPart? {
                asked += offset
                return super.library(query, offset, limit)
            }
        }
        val model = LibraryModel(app(core), "movies").used()
        runCurrent()
        assertEquals(500, model.listing?.total)
        assertEquals("m1", model.cards[0]?.id)
        assertNull(model.cards[300])
        model.show(300)
        model.show(310)
        runCurrent()
        assertEquals("m301", model.cards[300]?.id)
        assertEquals(listOf(0u, 300u), asked)
    }

    @Test fun `a part of an older list is dropped`() = check {
        val gate = CompletableDeferred<Unit>()
        val core = object : FakeCore(movies = 200) {
            override suspend fun library(query: LibraryQuery, offset: UInt, limit: UInt): LibraryPart? {
                val part = super.library(query, offset, limit)
                if (offset > 0u) gate.await()
                return part
            }
        }
        val model = LibraryModel(app(core), "movies").used()
        runCurrent()
        model.show(100)
        runCurrent()
        core.movies.removeAt(0)
        core.change()
        runCurrent()
        gate.complete(Unit)
        runCurrent()
        assertEquals(199, model.listing?.total)
        assertNull(model.cards[100])
        model.show(100)
        runCurrent()
        assertEquals("m102", model.cards[100]?.id)
    }

    @Test fun `a slow answer to the filter before is dropped`() = check {
        val gate = CompletableDeferred<Unit>()
        val core = object : FakeCore(movies = 10) {
            override suspend fun library(query: LibraryQuery, offset: UInt, limit: UInt): LibraryPart? {
                val part = super.library(query, offset, limit)
                if (query.filter == WatchFilter.ALL) gate.await()
                return part
            }
        }
        core.watched += "m1"
        val model = LibraryModel(app(core), "movies").used()
        runCurrent()
        model.change(LibraryQuery("movies", SortBy.TITLE, WatchFilter.UNWATCHED, null))
        runCurrent()
        gate.complete(Unit)
        runCurrent()
        assertEquals(9, model.listing?.total)
        assertEquals("m2", model.cards[0]?.id)
    }

    @Test fun `titles past the end of a shorter list go away`() = check {
        val core = FakeCore(movies = 10)
        val model = LibraryModel(app(core), "movies").used()
        runCurrent()
        repeat(4) { core.movies.removeAt(core.movies.lastIndex) }
        core.change()
        runCurrent()
        assertEquals((0..5).toSet(), model.cards.keys.toSet())
    }

    // Details

    @Test fun `details show the first server before the others`() = check {
        val others = CompletableDeferred<Unit>()
        val core = object : FakeCore() {
            override suspend fun knownDetails(item: ItemKey): Details? = null
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                if (merged) others.await()
                return details(item.itemId, "s1", more = !merged)
            }
        }
        val model = DetailsModel(app(core), key("m1"), SavedStateHandle()).used()
        runCurrent()
        assertEquals(true, model.page?.moreCopies)
        others.complete(Unit)
        runCurrent()
        assertEquals(false, model.page?.moreCopies)
        assertNull(model.problem)
    }

    @Test fun `details that never loaded say why`() = check {
        val core = object : FakeCore() {
            override suspend fun knownDetails(item: ItemKey): Details? = null
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details = throw failure("Offline")
        }
        val model = DetailsModel(app(core), key("m1"), SavedStateHandle()).used()
        runCurrent()
        assertNull(model.page)
        assertEquals("Offline", model.problem)
    }

    @Test fun `a show's episodes are there before the rest, and its other seasons are made ready`() = check {
        val rest = CompletableDeferred<Unit>()
        val seasons = listOf(Season("s1", "Season 1", false), Season("s2", "Season 2", false))
        val core = object : FakeCore() {
            var known = details("show").copy(seasons = emptyList())
            override suspend fun knownDetails(item: ItemKey) = known
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                rest.await()
                return known.copy(season = season ?: "s1")
            }
        }
        val model = DetailsModel(app(core), key("show"), SavedStateHandle()).used()
        runCurrent()
        assertTrue(model.busy)
        core.known = core.known.copy(seasons = seasons, season = "s1")
        core.events.onEvent(CoreEvent.PageArrived("server", "another"))
        runCurrent()
        assertEquals(0, model.page?.seasons?.size)
        core.events.onEvent(CoreEvent.PageArrived("server", "show"))
        runCurrent()
        assertEquals(2, model.page?.seasons?.size)
        // Chosen meanwhile, a season doesn't take the rest of the page away.
        model.select("s2")
        runCurrent()
        assertTrue(model.busy)
        rest.complete(Unit)
        runCurrent()
        assertFalse(model.busy)
        assertEquals("s2", model.page?.season)
        assertEquals(listOf("seasons of show"), core.ready)
    }

    @Test fun `a season that fails to load goes back, one that loads is kept`() = check {
        val asked = mutableListOf<String?>()
        val core = object : FakeCore() {
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                asked += season
                return details(item.itemId, season ?: "s1")
            }

            override suspend fun selectSeason(item: ItemKey, season: String) =
                if (season == "s2") throw failure("No") else details(item.itemId, season)
        }
        val saved = SavedStateHandle()
        val model = DetailsModel(app(core), key("m1"), saved).used()
        runCurrent()
        model.select("s2")
        assertEquals("s2", model.page?.season)
        runCurrent()
        assertEquals("s1", model.page?.season)
        assertEquals("No", core.events.message()?.text)
        model.select("s3")
        runCurrent()
        assertEquals("s3", model.page?.season)
        // As after the system closed the app.
        DetailsModel(app(core), key("m1"), saved).used()
        runCurrent()
        assertEquals(listOf(null, "s3"), asked)
    }

    @Test fun `playing a season starts its first episode that wasn't watched, and another season is loaded first`() = check {
        fun episode(id: String, played: Boolean) = Episode(card(id).copy(kind = ItemKind.EPISODE, played = played), null, null, "")
        val core = object : FakeCore() {
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean) =
                details(item.itemId, season ?: "s1").copy(episodes = listOf(episode("e1", true), episode("e2", false), episode("e3", false)))

            override suspend fun selectSeason(item: ItemKey, season: String) =
                if (season == "s3") throw failure("No") else details(item.itemId, season).copy(episodes = listOf(episode("f1", true), episode("f2", true)))
        }
        val model = DetailsModel(app(core), key("show"), SavedStateHandle()).used()
        runCurrent()
        assertEquals("e2", model.startOf("s1")?.id)
        // All of it was watched, so it begins again.
        assertEquals("f1", model.startOf("s2")?.id)
        assertEquals("s2", model.page?.season)
        assertEquals("nothing of another season", null, model.startOf("s3"))
        assertEquals("s2", model.page?.season)
    }

    @Test fun `a season that hasn't begun has nothing to play, and the page stays on it`() = check {
        val asked = mutableListOf<Pair<String?, Boolean>>()
        val coming = "unreleased::2"
        fun seasons(begun: Boolean) = listOf(Season("s1", "Season 1", false), if (begun) Season("s2", "Season 2", false) else Season(coming, "Season 2", false, unreleased = true))
        val soon = listOf(Upcoming("S02E01", "Back", "", "Tomorrow", null, null))
        var begun = false
        val core = object : FakeCore() {
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                asked += season to merged
                val page = details(item.itemId, if (begun) "s2" else season ?: "s1", more = !merged).copy(seasons = seasons(begun))
                // The opened server doesn't know of it, so its page is on no season.
                return if (merged) page.copy(upcoming = soon.takeIf { page.season == coming }.orEmpty()) else page.copy(season = page.season.takeIf { it != coming })
            }

            override suspend fun selectSeason(item: ItemKey, season: String) = details(item.itemId, season).copy(seasons = seasons(begun), upcoming = soon)
        }
        val saved = SavedStateHandle()
        val model = DetailsModel(app(core), key("show"), saved).used()
        runCurrent()
        assertNull(model.startOf(coming))
        assertEquals(coming, model.page?.season)
        assertEquals(soon, model.page?.upcoming)
        model.load()
        runCurrent()
        assertEquals(coming, model.page?.season)
        begun = true
        model.load()
        runCurrent()
        model.load()
        runCurrent()
        assertEquals(listOf(null to false, "s1" to true, coming to false, coming to true, coming to false, coming to true, "s2" to false, "s2" to true), asked)
    }

    @Test fun `a page loads again for a library that came later, and on another day`() = check {
        var loads = 0
        var line = "Next episode airs tomorrow"
        var inLibrary = 1
        var asked = 0
        var offline = false
        var gate = CompletableDeferred<Unit>()
        val core = object : FakeCore() {
            fun page(season: String) = details("show", season, inLibrary > asked).copy(next = NextEpisode(line, "S01E02", "s1"))
            override suspend fun knownDetails(item: ItemKey) = page("s1")
            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                loads++
                // The opened copy fails once another server has the show.
                if (offline || (inLibrary > 1 && !merged)) throw failure("Offline")
                asked = inLibrary
                gate.await()
                return page("s1").copy(moreCopies = false)
            }

            override suspend fun selectSeason(item: ItemKey, season: String): Details {
                gate.await()
                return page(season)
            }
        }
        val model = DetailsModel(app(core), key("show"), SavedStateHandle()).used()
        suspend fun libraryComes() {
            inLibrary++
            core.events.onEvent(CoreEvent.LibraryChanged)
        }
        runCurrent()
        libraryComes()
        runCurrent()
        assertEquals("not while it loads", 1, loads)
        gate.complete(Unit)
        runCurrent()
        assertEquals("but when it is done", 2, loads)
        libraryComes()
        runCurrent()
        assertEquals(3, loads)
        gate = CompletableDeferred()
        model.select("s2")
        runCurrent()
        libraryComes()
        runCurrent()
        assertEquals(3, loads)
        gate.complete(Unit)
        runCurrent()
        assertEquals("after another season too", 4, loads)
        core.events.onEvent(CoreEvent.LibraryChanged)
        model.lookAtDay()
        runCurrent()
        assertEquals("nothing is new", 4, loads)
        // The day is right without a server too.
        offline = true
        line = "Next episode airs today"
        model.lookAtDay(now = 1)
        runCurrent()
        assertEquals(5, loads)
        assertEquals(line, model.page?.next?.line)
    }

    @Test fun `what was on its way doesn't undo a page, and a season chosen meanwhile still asks every server`() = check {
        val asked = mutableListOf<Pair<String?, Boolean>>()
        var early: CompletableDeferred<Unit>? = null
        var rest = CompletableDeferred<Unit>()
        var more = false
        val core = object : FakeCore() {
            override suspend fun knownDetails(item: ItemKey): Details {
                val known = details("show", "s1", more)
                early?.await()
                return known
            }

            override suspend fun details(item: ItemKey, season: String?, merged: Boolean): Details {
                asked += season to merged
                if (merged) rest.await()
                return details("show", season ?: "s1", more = !merged).copy(next = NextEpisode("Tomorrow", "S01E02", "s1"))
            }
        }
        val model = DetailsModel(app(core), key("show"), SavedStateHandle()).used()
        runCurrent()
        early = CompletableDeferred()
        core.events.onEvent(CoreEvent.PageArrived("server", "show"))
        runCurrent()
        rest.complete(Unit)
        runCurrent()
        early.complete(Unit)
        runCurrent()
        assertEquals("Tomorrow", model.page?.next?.line)
        rest = CompletableDeferred()
        more = true
        core.events.onEvent(CoreEvent.LibraryChanged)
        runCurrent()
        model.select("s2")
        runCurrent()
        rest.complete(Unit)
        runCurrent()
        assertEquals("s2", model.page?.season)
        // The same when the opened server's page is there and the others' is on its way.
        rest = CompletableDeferred()
        model.load()
        runCurrent()
        model.select("s3")
        rest.complete(Unit)
        runCurrent()
        assertEquals("s3", model.page?.season)
        assertEquals(listOf(null to false, "s1" to true, null to true, "s2" to true, "s2" to false, "s2" to true, "s3" to true), asked)
    }

    // People

    @Test fun `a person that failed to load can be tried again and shows new marks`() = check {
        var fails = true
        val core = object : FakeCore() {
            override suspend fun person(person: PersonKey) = if (fails) throw failure("Offline") else super.person(person)
            override suspend fun knownPerson(person: PersonKey) =
                super.knownPerson(person)?.let { page -> page.copy(titles = page.titles.map { it.copy(played = it.id in watched) }) }
        }
        val model = PersonModel(app(core), Someone.key, null).used()
        runCurrent()
        assertNull(model.page)
        assertEquals("Offline", model.problem)
        fails = false
        model.load()
        runCurrent()
        assertNull(model.problem)
        assertEquals(8, model.page?.titles?.size)
        core.watched += "m2"
        core.change(CoreEvent.ItemChanged("server", "m2"))
        runCurrent()
        assertEquals(listOf("m2"), model.page?.titles?.filter { it.played }?.map { it.id })
    }

    // Home's settings

    /** Saves as the core does: libraries that are left out stay as they are. */
    private open class HomeCore : FakeCore() {
        var saved = HomeSettings(emptyList(), 100u, 100u, libraries = listOf(LibraryChoice("films", "Films", true), LibraryChoice("kids", "Kids", false)))
        val changes = mutableListOf<HomeSettings>()

        override suspend fun homeSettings() = saved

        override suspend fun setHomeSettings(settings: HomeSettings) {
            changes += settings
            saved = settings.copy(libraries = saved.libraries.map { old -> settings.libraries.find { it.id == old.id } ?: old })
            events.onEvent(CoreEvent.LibraryChanged)
        }
    }

    @Test fun `only the library that was switched is saved`() = check {
        val core = HomeCore()
        val model = AppModel(app(core)).used()
        runCurrent()
        model.changeHome { copy(cardPercent = 80u) }
        model.changeHome { copy(libraries = libraries.map { if (it.id == "films") it.copy(shown = false) else it }) }
        runCurrent()
        assertEquals(listOf(80u, 80u), core.changes.map { it.cardPercent })
        assertEquals(listOf(emptyList(), listOf(LibraryChoice("films", "Films", false))), core.changes.map { it.libraries })
    }

    @Test fun `libraries that are combined or arrive show up in the settings`() = check {
        val core = HomeCore()
        val model = AppModel(app(core)).used()
        runCurrent()
        for (event in listOf(CoreEvent.LibraryChanged, CoreEvent.AccountChanged)) {
            core.saved = core.saved.copy(libraries = listOf(LibraryChoice("films", "$event", true)))
            core.events.onEvent(event)
            runCurrent()
            assertEquals(core.saved, model.home.value)
        }
    }

    @Test fun `loading again does not undo a change that is being saved`() = check {
        val gate = CompletableDeferred<Unit>()
        val core = object : HomeCore() {
            var slowly = false

            override suspend fun homeSettings() = saved.also { if (slowly) delay(100) }

            override suspend fun setHomeSettings(settings: HomeSettings) {
                gate.await()
                super.setHomeSettings(settings)
            }
        }
        val model = AppModel(app(core)).used()
        runCurrent()
        // One change while the settings are being read, one before that.
        core.slowly = true
        core.events.onEvent(CoreEvent.LibraryChanged)
        runCurrent()
        model.changeHome { copy(cardPercent = 80u) }
        advanceTimeBy(1_000)
        assertEquals(80u, model.home.value?.cardPercent)
        core.events.onEvent(CoreEvent.LibraryChanged)
        model.changeHome { copy(spotlightPercent = 70u) }
        advanceTimeBy(1_000)
        assertEquals(80u to 70u, model.home.value?.run { cardPercent to spotlightPercent })
        core.saved = core.saved.copy(libraries = listOf(LibraryChoice("films", "Movies", true)))
        gate.complete(Unit)
        advanceTimeBy(1_000)
        assertEquals(core.saved, model.home.value)
        assertEquals(80u to 70u, core.saved.run { cardPercent to spotlightPercent })
        assertEquals("Movies", core.saved.libraries.single().name)
    }

    @Test fun `a change that can't be saved is taken back`() = check {
        val core = object : HomeCore() {
            override suspend fun setHomeSettings(settings: HomeSettings) = throw failure("The disk is full")
        }
        val model = AppModel(app(core)).used()
        runCurrent()
        model.changeHome { copy(cardPercent = 80u) }
        runCurrent()
        assertEquals("The disk is full", core.events.message()?.text)
        assertEquals(100u, model.home.value?.cardPercent)
    }

    @Test fun `a change that could not be saved is not saved with the next one`() = check {
        val core = object : HomeCore() {
            var failures = 1

            override suspend fun setHomeSettings(settings: HomeSettings) {
                if (failures-- > 0) throw failure("The disk is full")
                super.setHomeSettings(settings)
            }
        }
        val model = AppModel(app(core)).used()
        runCurrent()
        model.changeHome { copy(cardPercent = 80u) }
        model.changeHome { copy(spotlightPercent = 70u) }
        runCurrent()
        assertEquals(100u to 70u, core.saved.run { cardPercent to spotlightPercent })
        assertEquals(core.saved, model.home.value)
    }

    @Test fun `a change that is still being saved is not for the next profile`() = check {
        val gate = CompletableDeferred<Unit>()
        val core = object : HomeCore() {
            override suspend fun setHomeSettings(settings: HomeSettings) {
                gate.await()
                // As the core does.
                if (settings.profile == saved.profile) super.setHomeSettings(settings)
            }
        }
        core.saved = core.saved.copy(profile = "ana")
        val model = AppModel(app(core)).used()
        runCurrent()
        model.changeHome { copy(cardPercent = 80u) }
        runCurrent()
        val ben = core.saved.copy(profile = "ben", cardPercent = 60u)
        core.saved = ben
        core.events.onEvent(CoreEvent.AccountChanged)
        runCurrent()
        assertEquals(ben, model.home.value)
        gate.complete(Unit)
        runCurrent()
        assertEquals(ben, core.saved)
        assertEquals(ben, model.home.value)
        model.changeHome { copy(cardPercent = 90u) }
        runCurrent()
        assertEquals(ben.copy(cardPercent = 90u), core.saved)
    }

    @Test fun `a change is left out when another profile is there for a moment`() = check {
        val core = HomeCore().apply { saved = saved.copy(profile = "ana") }
        val model = AppModel(app(core)).used()
        runCurrent()
        val ana = core.saved
        model.changeHome { copy(cardPercent = 80u) }
        core.saved = ana.copy(profile = "ben", cardPercent = 60u)
        runCurrent()
        assertEquals(emptyList<HomeSettings>(), core.changes)
        core.saved = ana
        core.events.onEvent(CoreEvent.AccountChanged)
        runCurrent()
        assertEquals(ana, model.home.value)
    }

    private fun sections(vararg of: HomeSection) = of.map { HomeSectionChoice(it, "$it", true) }

    @Test fun `a section that could not be changed is not saved with the next one`() = check {
        val (spotlight, next, watching, movies) = sections(HomeSection.SPOTLIGHT, HomeSection.NEXT_UP, HomeSection.CONTINUE_WATCHING, HomeSection.RECENT_MOVIES)
        val core = object : HomeCore() {
            var failures = 0

            override suspend fun setHomeSettings(settings: HomeSettings) {
                if (failures-- > 0) throw failure("The disk is full")
                super.setHomeSettings(settings)
            }
        }
        core.saved = core.saved.copy(sections = listOf(spotlight, next, watching, movies))
        val model = AppModel(app(core)).used()
        runCurrent()
        core.failures = 2
        model.changeHome { copy(sections = sections.turned(next.section, false)) }
        model.changeHome { copy(sections = sections.moved(movies.section, null)) }
        model.changeHome { copy(sections = sections.moved(next.section, watching.section)) }
        model.changeHome { copy(sections = sections.turned(movies.section, false)) }
        runCurrent()
        assertEquals(listOf(spotlight, watching, next, movies.copy(enabled = false)), core.saved.sections)
        assertEquals(core.saved, model.home.value)
    }

    @Test fun `a section goes where it is put and the spotlight stays`() {
        val (next, spotlight, watching, movies) = sections(HomeSection.NEXT_UP, HomeSection.SPOTLIGHT, HomeSection.CONTINUE_WATCHING, HomeSection.RECENT_MOVIES)
        val all = listOf(next, spotlight, watching, movies)
        assertEquals(listOf(movies, spotlight, next, watching), all.moved(movies.section, null))
        assertEquals(listOf(watching, spotlight, next, movies), all.moved(next.section, watching.section))
        assertEquals(listOf(watching, spotlight, movies, next), all.moved(next.section, movies.section))
    }

    // Language

    @Test fun `texts follow the chosen language or else the device's`() = check {
        val before = Locale.getDefault()
        try {
            Locale.setDefault(Locale.CANADA_FRENCH)
            val model = AppModel(app(FakeCore())).used()
            model.loadLanguage()
            runCurrent()
            assertEquals("Accueil", tr("Home"))
            assertEquals("a text without French", tr("a text without French"))
            model.setLanguage("en")
            runCurrent()
            assertEquals("Home", tr("Home"))
            assertEquals("en", model.language.value?.chosen)
            model.setLanguage(null)
            runCurrent()
            assertEquals("Accueil", tr("Home"))
        } finally {
            Locale.setDefault(before)
            Texts.inUse = emptyMap()
        }
    }

    @Test fun `values go into a text in order`() {
        assertEquals("3 of 10", trf("{} of {}", 3, 10))
        assertEquals("a {} b", trf("a {} {}", "{}", "b"))
        assertEquals("a and ", trf("{} and {}", "a"))
    }

    // Search

    @Test fun `search waits for a pause and only answers the last words`() = check {
        val asked = mutableListOf<String>()
        val core = object : FakeCore() {
            override suspend fun search(query: String, limit: UInt): SearchResults {
                asked += query
                return super.search(query, limit)
            }
        }
        val model = SearchModel(app(core)).used()
        runCurrent()
        for (words in listOf("t", "ti", "title m2")) {
            model.query = words
            Snapshot.sendApplyNotifications()
            advanceTimeBy(50)
        }
        advanceTimeBy(500)
        assertEquals(listOf("title m2"), asked)
        assertEquals(listOf("m2", "m20"), model.results?.cards?.map { it.id })
        core.movies.removeAt(1)
        core.change()
        advanceTimeBy(500)
        assertEquals(listOf("m20"), model.results?.cards?.map { it.id })
        model.query = " "
        Snapshot.sendApplyNotifications()
        advanceTimeBy(500)
        assertNull(model.results)
    }

    // Sign-in

    private open class SignInCore : FakeCore() {
        var unified = false
        var cancelled = false
        val approved = CompletableDeferred<Unit>()

        override suspend fun publicUsers(serverId: String) = listOf(PublicUser("user", "tester", null, true))
        override suspend fun addServer(address: String, otherAddress: String, name: String) =
            if (address == "http://ok") "server" else throw failure("No server there")

        override suspend fun signIn(serverId: String, username: String, password: String, link: Boolean) {
            if (password != "right") throw failure("Wrong password")
        }

        override suspend fun accounts(): Accounts = super.accounts().copy(unified = unified)
        override suspend fun setUnifiedLibrary(enabled: Boolean) {
            unified = enabled
        }

        override suspend fun quickConnect(serverId: String): QuickConnect = object : QuickConnect(NoHandle) {
            override fun code() = "123456"
            override suspend fun finish(link: Boolean) = try {
                approved.await()
            } catch (e: kotlinx.coroutines.CancellationException) {
                cancelled = true
                throw e
            }
        }
    }

    @Test fun `signing in with a password`() = check {
        val model = SignInModel(app(SignInCore()), SignInStep.Address, link = false).used()
        model.connect("http://wrong", "")
        runCurrent()
        assertEquals("No server there", model.problem)
        assertEquals(SignInStep.Address, model.step)
        model.connect(" http://ok ", "")
        runCurrent()
        assertEquals(SignInStep.User("server"), model.step)
        assertNull(model.problem)
        assertEquals(listOf("tester"), model.people.map { it.name })
        model.signIn("server", "tester", "wrong")
        runCurrent()
        assertEquals("Wrong password", model.problem)
        assertFalse(model.done || model.busy)
        model.signIn("server", "tester", "right")
        runCurrent()
        assertTrue(model.done)
    }

    @Test fun `leaving Quick Connect stops waiting for it`() = check {
        val core = SignInCore()
        val model = SignInModel(app(core), SignInStep.User("server"), link = true).used()
        model.quickConnect("server")
        runCurrent()
        assertEquals(SignInStep.Code("server", "123456"), model.step)
        assertTrue(model.back())
        runCurrent()
        assertTrue(core.cancelled)
        assertEquals(SignInStep.User("server"), model.step)
        assertFalse(model.done || model.busy)
        assertFalse(model.back())
        model.quickConnect("server")
        runCurrent()
        core.approved.complete(Unit)
        runCurrent()
        assertTrue(model.done)
        assertTrue(core.unified)
    }
}
