package io.github.denindavis01.crustyfin

import io.github.denindavis01.crustyfin.core.Accounts
import io.github.denindavis01.crustyfin.core.AppUpdate
import io.github.denindavis01.crustyfin.core.Card
import io.github.denindavis01.crustyfin.core.CardRow
import io.github.denindavis01.crustyfin.core.Choice
import io.github.denindavis01.crustyfin.core.CoreEvent
import io.github.denindavis01.crustyfin.core.CoreException
import io.github.denindavis01.crustyfin.core.CrustyCoreInterface
import io.github.denindavis01.crustyfin.core.Details
import io.github.denindavis01.crustyfin.core.DeviceCaps
import io.github.denindavis01.crustyfin.core.Download
import io.github.denindavis01.crustyfin.core.DownloadAnswer
import io.github.denindavis01.crustyfin.core.DownloadProblem
import io.github.denindavis01.crustyfin.core.DownloadProgress
import io.github.denindavis01.crustyfin.core.DownloadState
import io.github.denindavis01.crustyfin.core.ErrorKind
import io.github.denindavis01.crustyfin.core.Facts
import io.github.denindavis01.crustyfin.core.Home
import io.github.denindavis01.crustyfin.core.HomeSection
import io.github.denindavis01.crustyfin.core.HomeSettings
import io.github.denindavis01.crustyfin.core.ItemKey
import io.github.denindavis01.crustyfin.core.ItemKind
import io.github.denindavis01.crustyfin.core.Language
import io.github.denindavis01.crustyfin.core.LanguageChoice
import io.github.denindavis01.crustyfin.core.LeftBehind
import io.github.denindavis01.crustyfin.core.Leaving
import io.github.denindavis01.crustyfin.core.LibraryKind
import io.github.denindavis01.crustyfin.core.LibraryPart
import io.github.denindavis01.crustyfin.core.LibraryQuery
import io.github.denindavis01.crustyfin.core.MediaLibrary
import io.github.denindavis01.crustyfin.core.NoHandle
import io.github.denindavis01.crustyfin.core.Person
import io.github.denindavis01.crustyfin.core.PersonKey
import io.github.denindavis01.crustyfin.core.PersonPage
import io.github.denindavis01.crustyfin.core.Playback
import io.github.denindavis01.crustyfin.core.PlaybackSettings
import io.github.denindavis01.crustyfin.core.PlayerSettings
import io.github.denindavis01.crustyfin.core.Profile
import io.github.denindavis01.crustyfin.core.RemoteCommand
import io.github.denindavis01.crustyfin.core.RemoteDevice
import io.github.denindavis01.crustyfin.core.RemoteDevices
import io.github.denindavis01.crustyfin.core.RemoteOrder
import io.github.denindavis01.crustyfin.core.RemotePlaying
import io.github.denindavis01.crustyfin.core.RemoteSession
import io.github.denindavis01.crustyfin.core.RemoteSetting
import io.github.denindavis01.crustyfin.core.RemoteTracks
import io.github.denindavis01.crustyfin.core.SearchResults
import io.github.denindavis01.crustyfin.core.Server
import io.github.denindavis01.crustyfin.core.ServerHealth
import io.github.denindavis01.crustyfin.core.SkipOffer
import io.github.denindavis01.crustyfin.core.Spotlight
import io.github.denindavis01.crustyfin.core.VersionKey
import io.github.denindavis01.crustyfin.core.WatchFilter
import java.lang.reflect.Proxy
import kotlinx.coroutines.CompletableDeferred

/** Fails for everything a test didn't expect to be asked. */
private val Nothing = Proxy.newProxyInstance(
    CrustyCoreInterface::class.java.classLoader, arrayOf(CrustyCoreInterface::class.java),
) { _, method, _ -> throw AssertionError("The core was asked for ${method.name}") } as CrustyCoreInterface

fun failure(detail: String) = CoreException.Failed(ErrorKind.entries.first(), detail)

fun key(id: String) = ItemKey("server", "user", id, null, null)

fun card(id: String, progress: Float? = null) = Card(
    key(id), id, ItemKind.MOVIE, "Title $id", "2020", null, null, null, played = false, favorite = false, progress = progress,
    minutesLeft = null, copies = emptyList(), server = null,
)

val NoFacts = Facts("", null, null, null, null, null, null, emptyList(), null, null)

val Someone = Person(PersonKey("server", "someone", "Ana Someone"), "Lead", null)
val Director = Person(PersonKey("server", "director", "Dee Director"), null, null)

fun details(id: String, season: String? = null, more: Boolean = false) =
    Details(
        card(id), NoFacts, null, null, directors = listOf(Director), writers = emptyList(), cinematographers = emptyList(), cast = listOf(Someone),
        versions = emptyList(), version = null, seasons = emptyList(), season = season, episodes = emptyList(), titles = emptyList(), titlesFailed = false, moreCopies = more, generation = 7uL,
    )

/** What a device plays, last [reported] as said. */
fun remotePlaying(id: String, reported: String = "1", server: String = "server", episode: Boolean = false) = RemotePlaying(
    RemoteSession(server, "session"), key(id), "file", "Title $id", "2020", null, episode, isChannel = false, positionSecs = 60.0,
    durationSecs = 6_000.0, paused = false, muted = false, volume = 40, audio = 1, subtitles = -1, canSeek = true, canFullscreen = true,
    controllable = true, reported = reported,
)

/** What a remote asks: to play [title], or else [what]. */
class FakeOrder(private val what: RemoteCommand? = null, private val title: ItemKey? = null, private val server: String = "server") :
    RemoteOrder(NoHandle) {
    var current = true
    override fun serverId() = server
    override fun isCurrent() = current
    override fun title() = title
    override fun command() = what
}

/** A core with one server, one library of movies and a few of them half watched. */
open class FakeCore(val events: AppEvents = AppEvents(), movies: Int = 20) : CrustyCoreInterface by Nothing {
    val movies = (1..movies).map { card("m$it") }.toMutableList()
    val watching = (1..4).map { card("m$it", 0.5f) }.toMutableList()
    val watched = mutableSetOf<String>()
    var version = 1uL
    private var removed: Pair<Int, Card>? = null

    private val profile = Profile("server", "user", "tester", null, true)

    fun change(event: CoreEvent = CoreEvent.LibraryChanged) {
        version++
        events.onEvent(event)
    }

    override suspend fun accounts() = Accounts(
        profile, false,
        listOf(Server("server", "Server", "Server", "http://10.0.2.2:1", otherAddress, null, chosenAddress, true, null, ServerHealth.ONLINE)),
        listOf(profile), unified = false, syncWatched = false, syncFavorites = false, combineByKind = false, bestCopyOnly = false,
    )

    var otherAddress: String? = null
    var chosenAddress: String? = null

    override suspend fun chooseAddress(serverId: String, address: String?) {
        chosenAddress = address
        change(CoreEvent.ServersChanged)
    }

    /** The titles whose pages were made ready. */
    val ready = mutableListOf<String>()

    override suspend fun loadAhead(items: List<ItemKey>) {
        ready += items.map { it.itemId }
    }

    override suspend fun loadSeasonsAhead(item: ItemKey) {
        ready += "seasons of ${item.itemId}"
    }

    override suspend fun libraries() = listOf(MediaLibrary("movies", "Movies", LibraryKind.MOVIES))

    override suspend fun home() = Home(
        listOf(Spotlight(movies[0], NoFacts), Spotlight(movies[1], NoFacts)),
        listOf(
            CardRow(HomeSection.CONTINUE_WATCHING, "Continue Watching", watching.toList()),
            CardRow(HomeSection.RECENT_MOVIES, "Recently Added Movies", movies.take(20)),
        ).filter { it.cards.isNotEmpty() },
        loading = false,
    )

    override suspend fun library(query: LibraryQuery, offset: UInt, limit: UInt): LibraryPart? {
        val all = movies.filter { query.filter != WatchFilter.UNWATCHED || it.id !in watched }
        return LibraryPart(
            "Movies", all.drop(offset.toInt()).take(limit.toInt()), all.size.toUInt(), emptyList(), version, false,
        )
    }

    override suspend fun search(query: String, limit: UInt) =
        SearchResults(movies.filter { it.title.contains(query, ignoreCase = true) }.take(limit.toInt()), false)

    override suspend fun knownDetails(item: ItemKey): Details? = details(item.itemId)

    override suspend fun details(item: ItemKey, season: String?, merged: Boolean) = details(item.itemId, season)

    override suspend fun person(person: PersonKey) = PersonPage("Born 12 March 1970", "", movies.take(8))

    override suspend fun knownPerson(person: PersonKey): PersonPage? = person(person)

    var languageChosen: String? = null

    /** French has one text here. */
    override suspend fun language(device: String): Language {
        val texts = if ((languageChosen ?: device) == "fr") mapOf("Home" to "Accueil") else emptyMap()
        return Language(languageChosen, listOf(LanguageChoice("en", "English"), LanguageChoice("fr", "Français")), texts)
    }

    override suspend fun setLanguage(code: String?) {
        languageChosen = code
    }

    var looks = true

    /** What GitHub has, or why it can't be asked. */
    var newest: () -> AppUpdate? = { null }
    var downloads: suspend (DownloadProgress) -> String = { throw failure("Not expected") }
    private var update: AppUpdate? = null

    override suspend fun looksForUpdates() = looks

    override suspend fun setLooksForUpdates(on: Boolean) {
        looks = on
    }

    override suspend fun knownUpdate() = update

    override suspend fun checkForUpdate(byItself: Boolean): AppUpdate? {
        if (byItself && !looks) return null
        update = newest()
        return update
    }

    override suspend fun downloadUpdate(update: AppUpdate, progress: DownloadProgress) = downloads(progress)

    var kept = emptyList<Download>()
    var onMetered = false

    /** What was asked about downloads, and whether they may run now. */
    val steered = mutableListOf<String>()
    var running = false

    fun keep(vararg downloads: Download) {
        kept = downloads.toList()
        events.onEvent(CoreEvent.DownloadsChanged)
    }

    override suspend fun downloads() = kept

    override suspend fun downloadsOnMetered() = onMetered

    override suspend fun setDownloadsOnMetered(on: Boolean) {
        onMetered = on
    }

    override suspend fun letDownloadsRun(run: Boolean) {
        running = run
    }

    /** What comes of asking for downloads. Without `device` someone wants them anyway. */
    var answer: DownloadAnswer = DownloadAnswer.Known
    var folder: String? = null
    var left = LeftBehind(0u, 0u, 0u, false)

    override suspend fun download(items: List<ItemKey>, version: VersionKey?, page: ULong?, device: DeviceCaps?): DownloadAnswer {
        steered += "add ${items.joinToString { it.itemId }}${if (device == null) " anyway" else ""}"
        return answer
    }

    override suspend fun updateDownload(id: String) {
        steered += "update $id"
    }

    override suspend fun downloadFolder() = folder

    override suspend fun setDownloadFolder(folder: String) {
        this.folder = folder
    }

    override suspend fun unsentTitles() = left.unsent

    override suspend fun leftBehind(leaving: Leaving) = left

    override suspend fun catchUpBefore(leaving: Leaving) {
        steered += "catch up"
    }

    override suspend fun leave(leaving: Leaving, keep: Boolean) {
        steered += "leave $keep"
    }

    override suspend fun resumeDownload(id: String) {
        steered += "resume $id"
    }

    override suspend fun pauseDownloads() {
        steered += "pause all"
    }

    override suspend fun removeDownload(id: String) {
        steered += "remove $id"
    }

    override suspend fun homeSettings() = HomeSettings(emptyList(), 100u, 100u)

    var player = PlayerSettings(
        swipeLevels = true, swipeSeek = true, pinchZoom = true, holdChapters = true, rememberBrightness = false, brightness = null,
        startFilled = false, backSecs = 10u, forwardSecs = 10u, chapterMarks = true, skipOffer = SkipOffer.ALL, skipOfferSecs = 10u,
        skipCredits = false, seekPictures = true, swipePictures = true,
    )

    override suspend fun playerSettings() = player

    override suspend fun setPlayerSettings(settings: PlayerSettings) {
        player = settings
    }

    override suspend fun keepBrightness(brightness: Float?) {
        player = player.copy(brightness = brightness)
    }

    override suspend fun playbackSettings(): PlaybackSettings {
        val one = Choice(listOf("One", "Two"), 0u)
        return PlaybackSettings(one, emptyList(), one, one, one, skipIntros = false, playNext = true, one, one, one)
    }

    override suspend fun remoteSetting() = RemoteSetting(on = true, blocked = emptyList())

    var playback = FakePlayback()

    override suspend fun play(item: ItemKey, version: VersionKey?, page: ULong?, fromStart: Boolean, device: DeviceCaps): Playback =
        playback

    var devices = emptyList<RemoteDevice>()

    /** What was sent to other devices, and to where. */
    val sent = mutableListOf<String>()

    /** What the devices do when something is sent to them. */
    var onSent: (RemoteCommand) -> Unit = {}

    /** Whether the title that is on its way plays there. */
    var arrival = CompletableDeferred<Boolean>()

    /** Holds up the answer to which devices there are. */
    var slow: CompletableDeferred<Unit>? = null

    override suspend fun remoteDevices(item: ItemKey?): RemoteDevices {
        val then = devices
        slow?.await()
        return RemoteDevices(then, false)
    }

    override suspend fun remoteDevice(id: String, serverId: String?) = RemoteDevices(devices.filter { it.id == id }, false)

    override suspend fun remoteSend(to: RemoteSession, command: RemoteCommand) {
        sent += "$command"
        onSent(command)
    }

    override suspend fun remoteTracks(item: ItemKey, version: String?) = RemoteTracks(emptyList(), emptyList())

    private suspend fun arrives(what: String): Boolean {
        sent += what
        return arrival.await()
    }

    override suspend fun remotePlay(item: ItemKey, version: VersionKey?, page: ULong?, deviceId: String) = arrives("play ${item.itemId} on $deviceId")

    override suspend fun remoteMove(from: String, to: String) = arrives("move $from to $to")

    override suspend fun remoteTake(from: String, device: DeviceCaps): Playback? {
        sent += "take $from"
        return playback
    }

    override suspend fun playSent(order: RemoteOrder, device: DeviceCaps): Playback? {
        sent += "sent ${order.title()?.itemId}"
        return playback.takeIf { order.isCurrent() }
    }

    /** Titles a device was done with. */
    val ended = mutableListOf<String>()

    override suspend fun remoteEnded(item: ItemKey) {
        ended += item.itemId
    }

    override fun callOffHandOver() {
        sent += "call off"
        arrival.complete(false)
    }

    override suspend fun setWatched(item: ItemKey, watched: Boolean) {
        if (watched) this.watched += item.itemId else this.watched -= item.itemId
        change()
    }

    override suspend fun removeFromRow(item: ItemKey, section: HomeSection) {
        val at = watching.indexOfFirst { it.key == item }
        removed = at to watching.removeAt(at)
        change()
        events.onEvent(CoreEvent.Message("Removed", false, 1uL))
    }

    override suspend fun undo(id: ULong) {
        removed?.let { (at, card) -> watching.add(at, card) }
        removed = null
        change()
    }
}

fun download(id: String, state: DownloadState, received: Long = 0, size: Long? = 1000, problem: DownloadProblem? = null) = Download(
    id, "Title $id", "2020", key(id), VersionKey(null, key(id).serverId, id, "source-$id"), emptyList(), null, null, null, null, false, "Attic",
    state, problem, received.toULong(), size?.toULong(), isUpdate = false, hasNewer = false, gone = false,
)
