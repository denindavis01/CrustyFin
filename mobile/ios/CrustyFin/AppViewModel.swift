import SwiftUI

@MainActor
final class AppViewModel: ObservableObject {
    @Published var path = NavigationPath()
    @Published private(set) var startupLoading = true
    @Published private(set) var session: Session?
    @Published private(set) var home: HomeResponse?
    @Published private(set) var homeLoading = false
    @Published private(set) var libraryItems: [MediaItem] = []
    @Published private(set) var libraryLoading = false
    @Published private(set) var detailsById: [String: DetailsResponse] = [:]
    @Published private(set) var detailsLoadingFor: String?
    @Published private(set) var seasonEpisodes: [MediaItem] = []
    @Published private(set) var episodesLoading = false
    @Published var searchQuery = ""
    @Published private(set) var searchResults: [MediaItem] = []
    @Published private(set) var searchLoading = false
    @Published private(set) var loginLoading = false
    @Published private(set) var playbackLoadingFor: String?
    @Published var errorMessage: String?

    private let repository = MobileRepository()
    private let sessionStore = SessionStore()
    private var searchTask: Task<Void, Never>?

    init() {
        restoreSavedSession()
    }

    private func report(_ error: Error) {
        errorMessage = error.localizedDescription
    }

    private func restoreSavedSession() {
        Task {
            guard let saved = sessionStore.load() else {
                startupLoading = false
                return
            }
            do {
                let restored = try await repository.restore(session: saved)
                session = restored
                try? sessionStore.save(restored)
                refreshHome()
            } catch {
                sessionStore.clear()
                report(error)
            }
            startupLoading = false
        }
    }

    func login(serverUrl: String, username: String, password: String) {
        guard !loginLoading else { return }
        loginLoading = true
        Task {
            do {
                let signedIn = try await repository.login(serverUrl: serverUrl, username: username, password: password)
                session = signedIn
                try? sessionStore.save(signedIn)
                refreshHome()
            } catch {
                report(error)
            }
            loginLoading = false
        }
    }

    func logout() {
        Task {
            try? await repository.logout()
            sessionStore.clear()
            session = nil
            home = nil
            detailsById = [:]
            libraryItems = []
            searchResults = []
            searchQuery = ""
            path = NavigationPath()
        }
    }

    func refreshHome() {
        guard session != nil else { return }
        homeLoading = true
        Task {
            do {
                home = try await repository.home()
            } catch {
                report(error)
            }
            homeLoading = false
        }
    }

    func openLibrary(_ library: LibraryViewItem) {
        libraryItems = []
        libraryLoading = true
        path.append(Route.library(library))
        Task {
            do {
                libraryItems = try await repository.library(library).items
            } catch {
                report(error)
            }
            libraryLoading = false
        }
    }

    func openDetails(_ item: MediaItem) {
        path.append(Route.details(item))
        loadDetails(item.id)
    }

    func loadDetails(_ itemId: String) {
        seasonEpisodes = []
        detailsLoadingFor = itemId
        Task {
            do {
                let loaded = try await repository.details(itemId)
                detailsById[itemId] = loaded
            } catch {
                report(error)
            }
            if detailsLoadingFor == itemId {
                detailsLoadingFor = nil
            }
        }
    }

    func loadSeasonEpisodes(_ season: SeasonItem) {
        episodesLoading = true
        Task {
            do {
                seasonEpisodes = try await repository.seasonEpisodes(seriesId: season.seriesId, seasonId: season.id).items
            } catch {
                report(error)
            }
            episodesLoading = false
        }
    }

    func play(_ item: MediaItem) {
        guard playbackLoadingFor == nil else { return }
        playbackLoadingFor = item.id
        Task {
            do {
                let playback = try await repository.playback(item.id)
                path.append(Route.player(playback))
            } catch {
                report(error)
            }
            playbackLoadingFor = nil
        }
    }

    func reportPlayback(_ playback: PlaybackResponse, event: String, positionSeconds: Double, paused: Bool) {
        Task {
            try? await repository.reportPlayback(playback, event: event, positionSeconds: positionSeconds, paused: paused)
        }
    }

    func toggleFavorite(_ item: MediaItem) {
        Task {
            do {
                try await repository.setFavorite(item.id, favorite: item.isFavorite != true)
                detailsById[item.id] = try await repository.details(item.id)
            } catch {
                report(error)
            }
        }
    }

    func togglePlayed(_ item: MediaItem) {
        Task {
            do {
                try await repository.markPlayed(item.id, played: item.isPlayed != true)
                detailsById[item.id] = try await repository.details(item.id)
            } catch {
                report(error)
            }
        }
    }

    func updateSearch(_ query: String) {
        searchQuery = query
        searchTask?.cancel()
        guard !query.isEmpty else {
            searchResults = []
            searchLoading = false
            return
        }
        searchLoading = true
        searchTask = Task {
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled else { return }
            do {
                let results = try await repository.search(query).items
                guard searchQuery == query else { return }
                searchResults = results
                searchLoading = false
            } catch {
                guard searchQuery == query else { return }
                report(error)
                searchLoading = false
            }
        }
    }
}
