import AVKit
import AVFoundation
import Combine
import SwiftUI

struct PlaybackView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var model: AppViewModel
    @StateObject private var controller: PlaybackController

    init(playback: PlaybackResponse) {
        _controller = StateObject(wrappedValue: PlaybackController(playback: playback))
    }

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.black.ignoresSafeArea()
            if controller.failed {
                Text("Playback failed on this device")
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let player = controller.player {
                VideoPlayer(player: player)
                    .ignoresSafeArea()
            } else {
                ProgressView("Preparing playback")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Button {
                dismiss()
            } label: {
                Image(systemName: "chevron.down.circle.fill")
                    .font(.system(size: 34))
                    .foregroundStyle(.white)
                    .shadow(radius: 6)
                    .padding(18)
            }
        }
        .toolbar(.hidden, for: .navigationBar)
        .onAppear {
            controller.reporter = { event, position, paused in
                model.reportPlayback(controller.playback, event: event, positionSeconds: position, paused: paused)
            }
            controller.start()
        }
        .onDisappear {
            controller.stop()
        }
    }
}

@MainActor
final class PlaybackController: ObservableObject {
    let playback: PlaybackResponse
    @Published var player: AVPlayer?
    @Published var failed = false
    var reporter: (@MainActor (String, Double, Bool) -> Void)?

    private var timeObserver: Any?
    private var statusObservation: NSKeyValueObservation?
    private var endObserver: NSObjectProtocol?
    private var useTranscoding = false
    private var started = false
    private var finished = false

    init(playback: PlaybackResponse) {
        self.playback = playback
    }

    func start() {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        configurePlayer(urlString: playback.authenticatedStreamUrl, position: Double(playback.startPositionSeconds))
    }

    private func configurePlayer(urlString: String, position: Double) {
        removeObservers()
        guard let url = URL(string: urlString) else { return }
        let item = AVPlayerItem(url: url)
        statusObservation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            Task { @MainActor [weak self] in
                guard let self, item.status == .failed else { return }
                if self.useTranscoding {
                    self.failed = true
                } else {
                    self.switchToTranscoding()
                }
            }
        }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime,
            object: item,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.finished = true
                self.reporter?("stop", self.currentPosition(), false)
            }
        }
        let nextPlayer = AVPlayer(playerItem: item)
        player = nextPlayer
        if position > 1 {
            nextPlayer.seek(to: CMTime(seconds: position, preferredTimescale: 600))
        }
        nextPlayer.play()
        if !started {
            started = true
            reporter?("start", position, false)
        }
        timeObserver = nextPlayer.addPeriodicTimeObserver(
            forInterval: CMTime(seconds: 10, preferredTimescale: 600),
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, let player = self.player, !self.finished else { return }
                self.reporter?("progress", self.currentPosition(), player.rate == 0)
            }
        }
    }

    private func switchToTranscoding() {
        guard !useTranscoding else { return }
        let directPosition = rawPlayerPosition()
        let originalResume = Double(playback.startPositionSeconds)
        let position = directPosition <= 1 && originalResume > 5 ? originalResume : directPosition
        useTranscoding = true
        configurePlayer(urlString: playback.authenticatedTranscodingUrl, position: position)
    }

    private func rawPlayerPosition() -> Double {
        guard let time = player?.currentTime(), time.isNumeric else { return 0 }
        return max(0, time.seconds)
    }

    private func currentPosition() -> Double {
        rawPlayerPosition()
    }

    private func removeObservers() {
        if let observer = timeObserver {
            player?.removeTimeObserver(observer)
            timeObserver = nil
        }
        statusObservation?.invalidate()
        statusObservation = nil
        if let endObserver {
            NotificationCenter.default.removeObserver(endObserver)
            self.endObserver = nil
        }
    }

    func stop() {
        guard !finished else {
            removeObservers()
            player?.pause()
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            player = nil
            return
        }
        let rawPosition = currentPosition()
        let preserveResume = rawPosition <= 0.1 && playback.startPositionSeconds > 5
        let position = preserveResume ? Double(playback.startPositionSeconds) : rawPosition
        let paused = player?.rate == 0
        removeObservers()
        player?.pause()
        reporter?("stop", position, paused)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        player = nil
    }
}
