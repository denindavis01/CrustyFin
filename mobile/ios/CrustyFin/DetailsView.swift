import SwiftUI

struct DetailsView: View {
    @EnvironmentObject private var model: AppViewModel
    let item: MediaItem

    var body: some View {
        Group {
            if let details = model.detailsById[item.id] {
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        DetailHero(item: details.item)
                        DetailActions(item: details.item)
                        if !details.item.overview.isEmpty {
                            Text(details.item.overview)
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 20)
                        }
                        if !details.seasons.isEmpty {
                            SeasonsSection(seasons: details.seasons)
                        }
                        if !details.children.isEmpty {
                            ChildrenSection(children: details.children)
                        }
                    }
                    .padding(.bottom, 30)
                }
            } else if model.detailsLoadingFor == item.id {
                ProgressView("Loading details")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView("Details unavailable", systemImage: "exclamationmark.triangle")
            }
        }
        .background(Color(red: 0.05, green: 0.05, blue: 0.06))
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct DetailHero: View {
    let item: MediaItem

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            AsyncImage(url: item.backdropURL) { phase in
                switch phase {
                case .success(let image):
                    image.resizable().scaledToFill()
                default:
                    Color(red: 0.13, green: 0.13, blue: 0.15)
                }
            }
            .frame(height: 230)
            .frame(maxWidth: .infinity)
            .clipped()
            VStack(alignment: .leading, spacing: 8) {
                Text(item.displayTitle)
                    .font(.largeTitle.weight(.heavy))
                if let tagline = item.tagline, !tagline.isEmpty {
                    Text(tagline)
                        .font(.headline)
                        .foregroundStyle(Color(red: 0.64, green: 0.9, blue: 0.21))
                }
                Text(item.metadataLine)
                    .foregroundStyle(.secondary)
                if let communityRating = item.communityRating {
                    Label(String(format: "%.1f", communityRating), systemImage: "star.fill")
                        .foregroundStyle(.yellow)
                }
                if !item.genres.isEmpty {
                    Text(item.genres.joined(separator: "  •  "))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 20)
        }
    }
}

struct DetailActions: View {
    @EnvironmentObject private var model: AppViewModel
    let item: MediaItem

    var body: some View {
        VStack(spacing: 12) {
            if item.isPlayable {
                Button {
                    model.play(item)
                } label: {
                    Label(model.playbackLoadingFor == item.id ? "Preparing" : "Play", systemImage: "play.fill")
                        .fontWeight(.bold)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .tint(Color(red: 0.64, green: 0.9, blue: 0.21))
                .disabled(model.playbackLoadingFor != nil)
            }
            HStack(spacing: 12) {
                Button {
                    model.toggleFavorite(item)
                } label: {
                    Label(item.isFavorite == true ? "Favorite" : "Add favorite", systemImage: item.isFavorite == true ? "heart.fill" : "heart")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                Button {
                    model.togglePlayed(item)
                } label: {
                    Label(item.isPlayed == true ? "Played" : "Mark played", systemImage: item.isPlayed == true ? "checkmark.circle.fill" : "checkmark.circle")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            }
        }
        .padding(.horizontal, 20)
    }
}

struct SeasonsSection: View {
    @EnvironmentObject private var model: AppViewModel
    let seasons: [SeasonItem]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Seasons")
                .font(.title2.weight(.heavy))
                .padding(.horizontal, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(seasons) { season in
                        Button {
                            model.loadSeasonEpisodes(season)
                        } label: {
                            VStack(alignment: .leading) {
                                Text(season.name)
                                    .font(.headline)
                                Text("\(season.episodeCount ?? 0) episodes")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(width: 130, alignment: .leading)
                            .padding(12)
                            .background(Color(red: 0.13, green: 0.13, blue: 0.15), in: RoundedRectangle(cornerRadius: 14))
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 20)
            }
            if model.episodesLoading {
                ProgressView()
                    .padding(.horizontal, 20)
            } else if !model.seasonEpisodes.isEmpty {
                VStack(spacing: 8) {
                    ForEach(model.seasonEpisodes) { episode in
                        EpisodeRow(item: episode)
                    }
                }
                .padding(.horizontal, 20)
            }
        }
    }
}

struct EpisodeRow: View {
    @EnvironmentObject private var model: AppViewModel
    let item: MediaItem

    var body: some View {
        HStack(spacing: 12) {
            AsyncImage(url: item.imageURL) { phase in
                switch phase {
                case .success(let image):
                    image.resizable().scaledToFill()
                default:
                    Color(red: 0.13, green: 0.13, blue: 0.15)
                }
            }
            .frame(width: 112, height: 63)
            .clipped()
            .clipShape(RoundedRectangle(cornerRadius: 10))
            VStack(alignment: .leading, spacing: 4) {
                Text(item.displayTitle)
                    .font(.headline)
                    .lineLimit(1)
                Text(item.overview)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            Spacer()
            Image(systemName: model.playbackLoadingFor == item.id ? "ellipsis.circle" : "play.circle")
                .foregroundStyle(Color(red: 0.64, green: 0.9, blue: 0.21))
        }
        .padding(10)
        .background(Color(red: 0.09, green: 0.09, blue: 0.1), in: RoundedRectangle(cornerRadius: 14))
        .contentShape(Rectangle())
        .onTapGesture { model.play(item) }
    }
}

struct ChildrenSection: View {
    @EnvironmentObject private var model: AppViewModel
    let children: [MediaItem]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Tracks")
                .font(.title2.weight(.heavy))
                .padding(.horizontal, 20)
            VStack(spacing: 8) {
                ForEach(children) { child in
                    HStack(spacing: 12) {
                        Text(child.title)
                            .font(.headline)
                            .lineLimit(1)
                        Spacer()
                        Text(child.durationMinutes > 0 ? "\(child.durationMinutes) min" : "")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Button {
                            model.play(child)
                        } label: {
                            Image(systemName: "play.circle.fill")
                                .font(.title2)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(12)
                    .background(Color(red: 0.09, green: 0.09, blue: 0.1), in: RoundedRectangle(cornerRadius: 14))
                }
            }
            .padding(.horizontal, 20)
        }
    }
}
