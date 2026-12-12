import Foundation

actor MobileRepository {
    private var initialized = false
    private var initializeTask: Task<Void, Error>?

    private func ensureInitialized() async throws {
        if initialized { return }
        if let initializeTask {
            try await initializeTask.value
            return
        }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let coreDir = base.appendingPathComponent("CrustyFin/Core", isDirectory: true)
        try FileManager.default.createDirectory(at: coreDir, withIntermediateDirectories: true)
        let task = Task<Void, Error> {
            let _: InitializeResponse = try await CoreBridge.call([
                "command": "initialize",
                "cacheDir": coreDir.path,
            ], as: InitializeResponse.self)
        }
        initializeTask = task
        do {
            try await task.value
            initialized = true
            initializeTask = nil
        } catch {
            initializeTask = nil
            throw error
        }
    }

    private func call<T: Decodable>(_ command: String, _ fields: [String: Any] = [:]) async throws -> T {
        try await ensureInitialized()
        var payload = fields
        payload["command"] = command
        return try await CoreBridge.call(payload, as: T.self)
    }

    func login(serverUrl: String, username: String, password: String) async throws -> Session {
        try await call("login", [
            "serverUrl": serverUrl,
            "username": username,
            "password": password,
        ])
    }

    func restore(session: Session) async throws -> Session {
        var fields: [String: Any] = [
            "serverUrl": session.serverUrl,
            "userId": session.userId,
            "username": session.username,
            "token": session.token,
        ]
        if let serverName = session.serverName { fields["serverName"] = serverName }
        if let serverId = session.serverId { fields["serverId"] = serverId }
        if let primaryImageTag = session.primaryImageTag { fields["primaryImageTag"] = primaryImageTag }
        if let localUrl = session.localUrl { fields["localUrl"] = localUrl }
        if let remoteUrl = session.remoteUrl { fields["remoteUrl"] = remoteUrl }
        return try await call("restoreSession", fields)
    }

    func logout() async throws {
        let _: EmptyResponse = try await call("logout")
    }

    func home() async throws -> HomeResponse {
        try await call("home")
    }

    func library(_ library: LibraryViewItem) async throws -> ItemsResponse {
        try await call("library", [
            "parentId": library.id,
            "collectionType": library.collectionType ?? "",
            "limit": 300,
        ])
    }

    func search(_ query: String) async throws -> ItemsResponse {
        try await call("search", [
            "query": query,
            "limit": 100,
        ])
    }

    func details(_ itemId: String) async throws -> DetailsResponse {
        try await call("details", ["itemId": itemId])
    }

    func seasonEpisodes(seriesId: String, seasonId: String) async throws -> ItemsResponse {
        try await call("seasonEpisodes", [
            "seriesId": seriesId,
            "seasonId": seasonId,
        ])
    }

    func playback(_ itemId: String) async throws -> PlaybackResponse {
        try await call("playback", ["itemId": itemId])
    }

    func reportPlayback(_ playback: PlaybackResponse, event: String, positionSeconds: Double, paused: Bool) async throws {
        var fields: [String: Any] = [
            "itemId": playback.item.id,
            "event": event,
            "positionSeconds": positionSeconds,
            "paused": paused,
        ]
        if let mediaSourceId = playback.mediaSourceId { fields["mediaSourceId"] = mediaSourceId }
        if let playSessionId = playback.playSessionId { fields["playSessionId"] = playSessionId }
        let _: EmptyResponse = try await call("reportPlayback", fields)
    }

    func setFavorite(_ itemId: String, favorite: Bool) async throws {
        let _: EmptyResponse = try await call("setFavorite", [
            "itemId": itemId,
            "favorite": favorite,
        ])
    }

    func markPlayed(_ itemId: String, played: Bool) async throws {
        let _: EmptyResponse = try await call("markPlayed", [
            "itemId": itemId,
            "played": played,
        ])
    }
}
