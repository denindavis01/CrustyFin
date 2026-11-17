import React, { useState, useMemo } from 'react';
import { Play, Search, ArrowUpDown, X, Check, Star, Heart } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface MoviesCatalogViewProps {
  movies: MediaItem[];
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
  isLoading?: boolean;
}

type SortOption = 'title-asc' | 'title-desc' | 'year-desc' | 'year-asc' | 'rating-desc' | 'duration-desc';
type StatusFilter = 'all' | 'unwatched' | 'favorites';

export const MoviesCatalogView: React.FC<MoviesCatalogViewProps> = ({
  movies,
  onPlay,
  onOpenDetails,
  onToggleWatched,
  onToggleFavorite,
  activeNavId,
  onSelectNav,
  isLoading = false,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  const [searchQuery, setSearchQuery] = useState('');
  const [selectedGenre, setSelectedGenre] = useState<string>('All');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [sortBy, setSortBy] = useState<SortOption>('title-asc');

  // Extract distinct genres from actual movie library
  const availableGenres = useMemo(() => {
    const genreSet = new Set<string>();
    movies.forEach((m) => {
      (m.genres || []).forEach((g) => {
        if (g && g.trim()) genreSet.add(g.trim());
      });
    });
    return ['All', ...Array.from(genreSet).sort()];
  }, [movies]);

  // Counts for status filters
  const counts = useMemo(() => {
    const base = movies.filter((m) => m.mediaType === 'Movie' || (!m.mediaType && !m.seriesTitle));
    return {
      all: base.length,
      unwatched: base.filter((m) => !m.isPlayed).length,
      favorites: base.filter((m) => m.isFavorite).length,
    };
  }, [movies]);

  // Filter and sort movies
  const filteredMovies = useMemo(() => {
    let result = [...movies];

    // Filter out TV shows if mixed in
    result = result.filter((m) => m.mediaType === 'Movie' || (!m.mediaType && !m.seriesTitle));

    // Status filter
    if (statusFilter === 'unwatched') {
      result = result.filter((m) => !m.isPlayed);
    } else if (statusFilter === 'favorites') {
      result = result.filter((m) => m.isFavorite);
    }

    // Search query
    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase().trim();
      result = result.filter(
        (m) =>
          m.title.toLowerCase().includes(q) ||
          (m.overview && m.overview.toLowerCase().includes(q)) ||
          (m.year && m.year.toString().includes(q))
      );
    }

    // Genre filter
    if (selectedGenre !== 'All') {
      result = result.filter((m) =>
        (m.genres || []).some((g) => g.toLowerCase() === selectedGenre.toLowerCase())
      );
    }

    // Sorting
    result.sort((a, b) => {
      switch (sortBy) {
        case 'title-asc':
          return a.title.localeCompare(b.title);
        case 'title-desc':
          return b.title.localeCompare(a.title);
        case 'year-desc':
          return (b.year || 0) - (a.year || 0);
        case 'year-asc':
          return (a.year || 0) - (b.year || 0);
        case 'rating-desc':
          return (b.communityRating || 0) - (a.communityRating || 0);
        case 'duration-desc':
          return (b.durationMinutes || 0) - (a.durationMinutes || 0);
        default:
          return 0;
      }
    });

    return result;
  }, [movies, statusFilter, searchQuery, selectedGenre, sortBy]);

  return (
    <div className="w-full my-4 select-none flex flex-col gap-5">
      {/* Page Title & Controls Strip */}
      <div className="flex flex-col md:flex-row md:items-center justify-between gap-4 pb-3.5 border-b border-white/5">
        <div>
          <h1 className="text-xl sm:text-2xl font-bold tracking-tight text-white">
            Movies
          </h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            {filteredMovies.length} movies available for direct MPV playback
          </p>
        </div>

        {/* Filter & Search Bar */}
        <div className="flex items-center gap-2.5 flex-wrap">
          {/* Live Search */}
          <div className="relative flex items-center">
            <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-3 pointer-events-none" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search movies..."
              className="bg-white/5 border border-white/10 rounded-full pl-8 pr-8 py-1.5 text-xs text-white placeholder-zinc-500 focus:outline-none focus:border-white/30 w-44 sm:w-60 transition-all"
            />
            {searchQuery && (
              <button
                onClick={() => setSearchQuery('')}
                className="absolute right-2.5 text-zinc-400 hover:text-white"
              >
                <X className="w-3 h-3" />
              </button>
            )}
          </div>

          {/* Sort Selector */}
          <div className="flex items-center gap-1 bg-white/5 border border-white/10 rounded-full px-3 py-1.5 text-xs text-zinc-300">
            <ArrowUpDown className="w-3 h-3 text-zinc-400" />
            <select
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as SortOption)}
              className="bg-transparent text-white text-xs focus:outline-none cursor-pointer"
            >
              <option value="title-asc" className="bg-zinc-900 text-white">Title (A-Z)</option>
              <option value="title-desc" className="bg-zinc-900 text-white">Title (Z-A)</option>
              <option value="rating-desc" className="bg-zinc-900 text-white">Highest Rated</option>
              <option value="year-desc" className="bg-zinc-900 text-white">Newest First</option>
              <option value="year-asc" className="bg-zinc-900 text-white">Oldest First</option>
              <option value="duration-desc" className="bg-zinc-900 text-white">Longest First</option>
            </select>
          </div>
        </div>
      </div>

      {/* Filter Tabs: Status (All / Unwatched / Favorites) & Genres */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 text-xs">
        {/* Status Toggle Pills */}
        <div className="flex items-center gap-1.5 bg-[#17171A] p-1 rounded-full border border-white/10 shrink-0 self-start">
          <button
            onClick={() => setStatusFilter('all')}
            className={`px-3 py-1 rounded-full text-xs font-semibold transition-all ${
              statusFilter === 'all'
                ? 'bg-white text-black shadow-sm'
                : 'text-zinc-400 hover:text-white'
            }`}
          >
            All ({counts.all})
          </button>
          <button
            onClick={() => setStatusFilter('unwatched')}
            className={`px-3 py-1 rounded-full text-xs font-semibold transition-all ${
              statusFilter === 'unwatched'
                ? 'bg-white text-black shadow-sm'
                : 'text-zinc-400 hover:text-white'
            }`}
          >
            Unwatched ({counts.unwatched})
          </button>
          <button
            onClick={() => setStatusFilter('favorites')}
            className={`px-3 py-1 rounded-full text-xs font-semibold transition-all flex items-center gap-1.5 ${
              statusFilter === 'favorites'
                ? 'bg-rose-500 text-white shadow-sm'
                : 'text-zinc-400 hover:text-white'
            }`}
          >
            <Heart className={`w-3 h-3 ${statusFilter === 'favorites' ? 'fill-current' : ''}`} />
            <span>Favorites ({counts.favorites})</span>
          </button>
        </div>

        {/* Genre Filter Pills Strip */}
        {availableGenres.length > 2 && (
          <div className="flex items-center gap-1.5 overflow-x-auto pb-1 no-scrollbar text-xs">
            {availableGenres.map((g) => (
              <button
                key={g}
                onClick={() => setSelectedGenre(g)}
                className={`px-3 py-1 rounded-full whitespace-nowrap transition-all ${
                  selectedGenre === g
                    ? 'bg-white text-black font-semibold shadow-sm'
                    : 'bg-white/5 text-zinc-400 hover:text-white hover:bg-white/10'
                }`}
              >
                {g}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Complete Responsive Grid of Movies with rounded-[20px] Direct-Fit Cards */}
      {filteredMovies.length === 0 ? (
        <div className="py-20 flex flex-col items-center justify-center text-center">
          <h3 className="text-base font-bold text-zinc-300">No movies found</h3>
          <p className="text-xs text-zinc-500 mt-1 max-w-sm">
            Try clearing the search query or selecting a different genre.
          </p>
          <button
            onClick={() => {
              setSearchQuery('');
              setSelectedGenre('All');
            }}
            className="mt-4 px-4 py-1.5 rounded-full bg-white/10 text-xs font-semibold text-white hover:bg-white/20"
          >
            Clear Filters
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 3xl:grid-cols-8 gap-4 py-3 px-1">
          {filteredMovies.map((media, idx) => {
            const navId = `movie-${media.id}`;
            const isFocused = activeNavId === navId;
            const ratingScore = media.communityRating ? media.communityRating.toFixed(1) : undefined;

            return (
              <div
                key={media.id}
                onClick={() => (onOpenDetails ? onOpenDetails(media) : onPlay(media))}
                onContextMenu={(e) => openContextMenu(media, e)}
                onMouseEnter={() => onSelectNav(navId)}
                onMouseLeave={() => onSelectNav('')}
                className="cursor-pointer group flex flex-col relative z-0 hover:z-10"
              >
                {/* Poster Card: Directly fits poster inside rounded-[20px] */}
                <div
                  className={`relative aspect-[2/3] w-full rounded-[20px] overflow-hidden bg-zinc-900 shadow-md transition-all duration-200 group-hover:shadow-2xl ${
                    isFocused
                      ? 'ring-2 ring-inset ring-white'
                      : 'group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80'
                  }`}
                >
                  <img
                    src={media.posterUrl}
                    alt={media.title}
                    className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-108"
                    onError={(e) => {
                      (e.target as HTMLImageElement).src = media.backdropUrl;
                    }}
                  />

                  {/* Card Action Buttons: Favorite Heart & Watched Check */}
                  <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 z-20">
                    {onToggleFavorite && (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          onToggleFavorite(media, !media.isFavorite);
                        }}
                        className={`w-6 h-6 rounded-full flex items-center justify-center transition-all shadow-md ${
                          media.isFavorite
                            ? 'bg-rose-500 text-white'
                            : 'bg-black/60 border border-white/20 text-white/50 hover:text-white hover:border-white'
                        }`}
                        title={media.isFavorite ? 'Remove Favorite' : 'Add to Favorites'}
                      >
                        <Heart className={`w-3.5 h-3.5 ${media.isFavorite ? 'fill-current text-white' : ''}`} />
                      </button>
                    )}

                    {onToggleWatched && (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          onToggleWatched(media, !media.isPlayed);
                        }}
                        className={`w-6 h-6 rounded-full flex items-center justify-center transition-all shadow-md ${
                          media.isPlayed
                            ? 'bg-emerald-500 text-black'
                            : 'bg-black/60 border border-white/20 text-white/50 hover:text-white hover:border-white'
                        }`}
                        title={media.isPlayed ? 'Watched' : 'Mark as Watched'}
                      >
                        <Check className="w-3.5 h-3.5 stroke-[3]" />
                      </button>
                    )}
                  </div>

                  {/* Play Overlay: touch target is only the middle button; poster clicks go to details page */}
                  <div className="absolute inset-0 bg-black/35 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity duration-150 pointer-events-none z-10">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onPlay(media);
                      }}
                      className="pointer-events-auto w-11 h-11 rounded-full bg-white text-black flex items-center justify-center shadow-xl transform group-hover:scale-105 active:scale-95 hover:bg-zinc-200 transition-all cursor-pointer"
                      title="Play in MPV"
                      aria-label={`Play ${media.title} in MPV`}
                    >
                      <Play className="w-5 h-5 fill-current translate-x-0.5" />
                    </button>
                  </div>

                  {/* Lower Inside Vignette with Genre & Rating */}
                  <div className="absolute inset-x-0 bottom-0 pt-10 pb-2.5 px-3 bg-gradient-to-t from-black/90 via-black/50 to-transparent flex flex-col justify-end pointer-events-none z-10">
                    <div className="flex items-center justify-center gap-1 text-[11px] font-semibold text-zinc-200">
                      <span>{media.genres?.[0] || 'Movie'}</span>
                      {ratingScore && (
                        <>
                          <span className="text-zinc-500">•</span>
                          <Star className="w-3 h-3 fill-amber-400 text-amber-400" />
                          <span>{ratingScore}</span>
                        </>
                      )}
                    </div>
                  </div>
                </div>

                {/* Movie Title & Year outside underneath */}
                <div className="mt-2 px-1">
                  <div className="text-xs sm:text-sm font-semibold text-white tracking-tight truncate group-hover:text-zinc-200">
                    {media.title}
                  </div>
                  {media.year ? (
                    <div className="text-xs text-zinc-400 font-normal mt-0.5">
                      {media.year}
                    </div>
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

export default MoviesCatalogView;
