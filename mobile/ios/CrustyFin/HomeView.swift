import SwiftUI

struct HomeView: View {
    @EnvironmentObject private var model: AppViewModel

    var body: some View {
        Group {
            if !model.searchQuery.isEmpty {
                SearchResultsView()
            } else if let home = model.home, !model.homeLoading {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 26) {
                        if !home.resume.isEmpty {
                            MediaRow(title: "Continue watching", items: home.resume)
                        }
                        if !home.nextUp.isEmpty {
                            MediaRow(title: "Next up", items: home.nextUp)
                        }
                        LibraryRow(libraries: home.libraries)
                        ForEach(home.latest, id: \.libraryId) { section in
                            MediaRow(title: "Latest in \(section.libraryName)", items: section.items)
                        }
                    }
                    .padding(.vertical)
                }
            } else {
                ProgressView("Loading your library")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(Color(red: 0.05, green: 0.05, blue: 0.06))
        .navigationTitle("CrustyFin")
        .searchable(text: Binding(
            get: { model.searchQuery },
            set: { model.updateSearch($0) }
        ), prompt: "Search your Jellyfin library")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Button("Refresh", action: model.refreshHome)
                    Button("Sign out", role: .destructive, action: model.logout)
                } label: {
                    Image(systemName: "person.crop.circle")
                }
            }
        }
    }
}

struct SearchResultsView: View {
    @EnvironmentObject private var model: AppViewModel
    private let columns = [GridItem(.adaptive(minimum: 132), spacing: 14)]

    var body: some View {
        if model.searchLoading {
            ProgressView("Searching")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if model.searchResults.isEmpty {
            ContentUnavailableView("No results", systemImage: "magnifyingglass")
        } else {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 16) {
                    ForEach(model.searchResults) { item in
                        MediaCard(item: item)
                            .onTapGesture { model.openDetails(item) }
                    }
                }
                .padding(20)
            }
        }
    }
}

struct LibraryRow: View {
    @EnvironmentObject private var model: AppViewModel
    let libraries: [LibraryViewItem]

    var body: some View {
        VStack(alignment: .leading) {
            Text("Libraries")
                .font(.title2.weight(.heavy))
                .padding(.horizontal, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 12) {
                    ForEach(libraries) { library in
                        VStack(alignment: .leading, spacing: 5) {
                            Text(library.name)
                                .font(.headline)
                                .lineLimit(2)
                            Text(library.collectionType?.capitalized ?? "Media")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .frame(width: 132, height: 78, alignment: .topLeading)
                        .padding(12)
                        .background(Color(red: 0.13, green: 0.13, blue: 0.15), in: RoundedRectangle(cornerRadius: 18))
                        .onTapGesture { model.openLibrary(library) }
                    }
                }
                .padding(.horizontal, 20)
            }
        }
    }
}

struct MediaRow: View {
    @EnvironmentObject private var model: AppViewModel
    let title: String
    let items: [MediaItem]

    var body: some View {
        VStack(alignment: .leading) {
            Text(title)
                .font(.title2.weight(.heavy))
                .padding(.horizontal, 20)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 12) {
                    ForEach(items) { item in
                        MediaCard(item: item, width: 142)
                            .onTapGesture { model.openDetails(item) }
                    }
                }
                .padding(.horizontal, 20)
            }
        }
    }
}

struct MediaCard: View {
    let item: MediaItem
    var width: CGFloat?

    private var wide: Bool {
        item.mediaType == "Episode" || item.mediaType == "Video"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .bottom) {
                AsyncImage(url: item.imageURL) { phase in
                    switch phase {
                    case .success(let image):
                        image.resizable().scaledToFill()
                    default:
                        Color(red: 0.13, green: 0.13, blue: 0.15)
                    }
                }
                .frame(maxWidth: .infinity)
                .aspectRatio(wide ? 16 / 9 : 2 / 3, contentMode: .fit)
                .clipped()
                if let progress = item.progress {
                    ProgressView(value: progress)
                        .progressViewStyle(.linear)
                        .tint(Color(red: 0.64, green: 0.9, blue: 0.21))
                        .frame(height: 4)
                }
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(item.displayTitle)
                    .font(.subheadline.weight(.bold))
                    .lineLimit(1)
                Text(item.metadataLine.isEmpty ? (item.mediaType ?? "Media") : item.metadataLine)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .padding(10)
        }
        .frame(width: width)
        .background(Color(red: 0.09, green: 0.09, blue: 0.1), in: RoundedRectangle(cornerRadius: 18))
        .clipShape(RoundedRectangle(cornerRadius: 18))
    }
}

struct LibraryViewScreen: View {
    @EnvironmentObject private var model: AppViewModel
    let library: LibraryViewItem
    private let columns = [GridItem(.adaptive(minimum: 132), spacing: 14)]

    var body: some View {
        Group {
            if model.libraryLoading {
                ProgressView("Loading \(library.name)")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 16) {
                        ForEach(model.libraryItems) { item in
                            MediaCard(item: item)
                                .onTapGesture { model.openDetails(item) }
                        }
                    }
                    .padding(20)
                }
            }
        }
        .background(Color(red: 0.05, green: 0.05, blue: 0.06))
        .navigationTitle(library.name)
    }
}
