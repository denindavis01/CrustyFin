import React, { useState, useMemo, useEffect, useRef } from 'react';
import {
  Disc3,
  Search,
  X,
  Play,
  Heart,
  Sparkles,
  Users,
  User,
  ListMusic,
  Music,
  Radio,
  Layers,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ArrowUpDown,
  Clock,
  ArrowLeft,
  Check,
  Loader2,
} from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';
import {
  fetchUserLibraryItems,
  fetchMusicArtists,
  MusicArtist,
  JellyfinSession,
} from '../services/jellyfinApi';

export type MusicViewOption =
  | 'Albums'
  | 'Suggestions'
  | 'Album artists'
  | 'Artists'
  | 'Playlists'
  | 'Songs'
  | 'Genres'
  | 'Collections';

const VIEW_OPTIONS: MusicViewOption[] = [
  'Albums',
  'Suggestions',
  'Album artists',
  'Artists',
  'Playlists',
  'Songs',
  'Genres',
  'Collections',
];

interface MusicCatalogViewProps {
  albums: MediaItem[];
  session?: JellyfinSession | null;
  parentId?: string;
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
  isLoading?: boolean;
}

type SortOption = 'artist-asc' | 'title-asc' | 'year-desc' | 'year-asc' | 'duration-desc';

export const MusicCatalogView: React.FC<MusicCatalogViewProps> = ({
  albums,
  session,
  parentId,
  onPlay,
  onOpenDetails,
  onToggleWatched,
  onToggleFavorite,
  activeNavId,
  onSelectNav,
  isLoading = false,
}) => {
  const { openContextMenu } = useMediaContextMenu();

  // Active Music View Mode
  const [currentView, setCurrentView] = useState<MusicViewOption>('Albums');
  const [isViewMenuOpen, setIsViewMenuOpen] = useState(false);
  const viewMenuRef = useRef<HTMLDivElement>(null);

  // Common Filters
  const [searchQuery, setSearchQuery] = useState('');
  const [selectedGenre, setSelectedGenre] = useState<string>('All');
  const [sortBy, setSortBy] = useState<SortOption>('artist-asc');

  // Drilldown states for Artist & Genre views
  const [drilledArtist, setDrilledArtist] = useState<string | null>(null);
  const [drilledGenre, setDrilledGenre] = useState<string | null>(null);

  // Async data states for server views
  const [songs, setSongs] = useState<MediaItem[]>([]);
  const [isLoadingSongs, setIsLoadingSongs] = useState(false);
  const [serverArtists, setServerArtists] = useState<MusicArtist[]>([]);
  const [serverAlbumArtists, setServerAlbumArtists] = useState<MusicArtist[]>([]);
  const [playlists, setPlaylists] = useState<MediaItem[]>([]);
  const [collections, setCollections] = useState<MediaItem[]>([]);
  const [isLoadingExtras, setIsLoadingExtras] = useState(false);

  // Close view menu when clicking outside
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (viewMenuRef.current && !viewMenuRef.current.contains(e.target as Node)) {
        setIsViewMenuOpen(false);
      }
    };
    if (isViewMenuOpen) {
      document.addEventListener('mousedown', handleClickOutside);
    }
    return () => document.removeEventListener('mousedown', handleClickOutside);
  }, [isViewMenuOpen]);

  // Reset drilldown when switching views
  useEffect(() => {
    setDrilledArtist(null);
    setDrilledGenre(null);
    setSearchQuery('');
  }, [currentView]);

  // Load songs on demand when user switches to 'Songs'
  useEffect(() => {
    if (currentView === 'Songs' && session && songs.length === 0 && !isLoadingSongs) {
      setIsLoadingSongs(true);
      fetchUserLibraryItems(session, parentId, 'music_songs', 1000)
        .then((items) => {
          setSongs(items);
        })
        .catch((err) => {
          console.warn('Could not fetch songs from server:', err);
        })
        .finally(() => {
          setIsLoadingSongs(false);
        });
    }
  }, [currentView, session, parentId, songs.length, isLoadingSongs]);

  // Load artists / album artists on demand
  useEffect(() => {
    if ((currentView === 'Artists' || currentView === 'Album artists') && session) {
      if (currentView === 'Artists' && serverArtists.length === 0) {
        setIsLoadingExtras(true);
        fetchMusicArtists(session, parentId, false)
          .then(setServerArtists)
          .catch((err) => console.warn('fetchMusicArtists error:', err))
          .finally(() => setIsLoadingExtras(false));
      } else if (currentView === 'Album artists' && serverAlbumArtists.length === 0) {
        setIsLoadingExtras(true);
        fetchMusicArtists(session, parentId, true)
          .then(setServerAlbumArtists)
          .catch((err) => console.warn('fetchMusicAlbumArtists error:', err))
          .finally(() => setIsLoadingExtras(false));
      }
    }
  }, [currentView, session, parentId, serverArtists.length, serverAlbumArtists.length]);

  // Load Playlists & Collections on demand
  useEffect(() => {
    if (session) {
      if (currentView === 'Playlists' && playlists.length === 0) {
        setIsLoadingExtras(true);
        fetchUserLibraryItems(session, undefined, 'playlists', 200)
          .then(setPlaylists)
          .catch((err) => console.warn('fetchPlaylists error:', err))
          .finally(() => setIsLoadingExtras(false));
      } else if (currentView === 'Collections' && collections.length === 0) {
        setIsLoadingExtras(true);
        fetchUserLibraryItems(session, parentId, 'collections', 200)
          .then(setCollections)
          .catch((err) => console.warn('fetchCollections error:', err))
          .finally(() => setIsLoadingExtras(false));
      }
    }
  }, [currentView, session, parentId, playlists.length, collections.length]);

  // Extract distinct genres from albums
  const availableGenres = useMemo(() => {
    const genreSet = new Set<string>();
    albums.forEach((m) => {
      (m.genres || []).forEach((g) => {
        if (g && g.trim() && g.toLowerCase() !== 'musicalbum') genreSet.add(g.trim());
      });
    });
    return ['All', ...Array.from(genreSet).sort()];
  }, [albums]);

  // Client-derived Album Artists with album list & count
  const derivedAlbumArtists = useMemo(() => {
    const map = new Map<
      string,
      { name: string; posterUrl: string; backdropUrl?: string; albums: MediaItem[]; yearSpan?: string }
    >();

    albums.forEach((album) => {
      const name = album.albumArtist?.trim() || 'Various Artists';
      const key = name.toLowerCase();
      if (!map.has(key)) {
        map.set(key, {
          name,
          posterUrl: album.posterUrl,
          backdropUrl: album.backdropUrl,
          albums: [album],
        });
      } else {
        const item = map.get(key)!;
        item.albums.push(album);
      }
    });

    return Array.from(map.values()).sort((a, b) => a.name.localeCompare(b.name));
  }, [albums]);

  // Combined Artists list
  const activeArtistsList = useMemo(() => {
    if (currentView === 'Album artists') {
      if (serverAlbumArtists.length > 0) {
        return serverAlbumArtists.map((sa) => {
          const matching = derivedAlbumArtists.find((da) => da.name.toLowerCase() === sa.name.toLowerCase());
          return {
            name: sa.name,
            posterUrl: sa.posterUrl || matching?.posterUrl || '',
            albumsCount: sa.albumCount || matching?.albums.length || 1,
            albums: matching?.albums || [],
          };
        });
      }
      return derivedAlbumArtists.map((da) => ({
        name: da.name,
        posterUrl: da.posterUrl,
        albumsCount: da.albums.length,
        albums: da.albums,
      }));
    } else {
      // All Artists
      if (serverArtists.length > 0) {
        return serverArtists.map((sa) => {
          const matching = derivedAlbumArtists.find((da) => da.name.toLowerCase() === sa.name.toLowerCase());
          return {
            name: sa.name,
            posterUrl: sa.posterUrl || matching?.posterUrl || '',
            albumsCount: sa.albumCount || matching?.albums.length || 1,
            albums: matching?.albums || [],
          };
        });
      }
      return derivedAlbumArtists.map((da) => ({
        name: da.name,
        posterUrl: da.posterUrl,
        albumsCount: da.albums.length,
        albums: da.albums,
      }));
    }
  }, [currentView, serverArtists, serverAlbumArtists, derivedAlbumArtists]);

  // Filter and sort albums
  const filteredAlbums = useMemo(() => {
    let result = [...albums];

    if (drilledArtist) {
      result = result.filter(
        (m) => (m.albumArtist || '').toLowerCase() === drilledArtist.toLowerCase()
      );
    }

    if (drilledGenre) {
      result = result.filter((m) =>
        (m.genres || []).some((g) => g.toLowerCase() === drilledGenre.toLowerCase())
      );
    } else if (selectedGenre !== 'All') {
      result = result.filter((m) =>
        (m.genres || []).some((g) => g.toLowerCase() === selectedGenre.toLowerCase())
      );
    }

    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase().trim();
      result = result.filter(
        (m) =>
          m.title.toLowerCase().includes(q) ||
          (m.albumArtist && m.albumArtist.toLowerCase().includes(q)) ||
          (m.year && m.year.toString().includes(q))
      );
    }

    result.sort((a, b) => {
      switch (sortBy) {
        case 'title-asc':
          return a.title.localeCompare(b.title);
        case 'artist-asc':
          return (a.albumArtist || a.title).localeCompare(b.albumArtist || b.title);
        case 'year-desc':
          return (b.year || 0) - (a.year || 0);
        case 'year-asc':
          return (a.year || 0) - (b.year || 0);
        default:
          return 0;
      }
    });

    return result;
  }, [albums, searchQuery, selectedGenre, sortBy, drilledArtist, drilledGenre]);

  // Filtered Songs list
  const filteredSongs = useMemo(() => {
    let list = [...songs];
    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase().trim();
      list = list.filter(
        (s) =>
          s.title.toLowerCase().includes(q) ||
          (s.albumArtist && s.albumArtist.toLowerCase().includes(q)) ||
          (s.seriesTitle && s.seriesTitle.toLowerCase().includes(q))
      );
    }

    list.sort((a, b) => {
      switch (sortBy) {
        case 'title-asc':
          return a.title.localeCompare(b.title);
        case 'artist-asc':
          return (a.albumArtist || '').localeCompare(b.albumArtist || '');
        case 'duration-desc':
          return (b.totalDurationSeconds || 0) - (a.totalDurationSeconds || 0);
        default:
          return (a.albumArtist || '').localeCompare(b.albumArtist || '');
      }
    });

    return list;
  }, [songs, searchQuery, sortBy]);

  // Curated genre objects
  const genreCards = useMemo(() => {
    const countsMap = new Map<string, { count: number; sampleCover: string }>();
    albums.forEach((alb) => {
      (alb.genres || []).forEach((g) => {
        if (!g || g.toLowerCase() === 'musicalbum') return;
        const key = g.trim();
        const existing = countsMap.get(key);
        if (!existing) {
          countsMap.set(key, { count: 1, sampleCover: alb.posterUrl });
        } else {
          existing.count += 1;
        }
      });
    });

    return Array.from(countsMap.entries())
      .map(([name, data]) => ({ name, count: data.count, sampleCover: data.sampleCover }))
      .sort((a, b) => b.count - a.count);
  }, [albums]);

  // Suggestions Collections
  const suggestions = useMemo(() => {
    const recent = [...albums]
      .sort((a, b) => (b.year || 0) - (a.year || 0))
      .slice(0, 12);

    const favorites = albums.filter((a) => a.isFavorite);
    const topRated = [...albums]
      .filter((a) => (a.communityRating || 0) >= 7.5)
      .sort((a, b) => (b.communityRating || 0) - (a.communityRating || 0))
      .slice(0, 12);

    return { recent, favorites, topRated };
  }, [albums]);

  // Format seconds into mm:ss
  const formatTime = (secs?: number) => {
    if (!secs || isNaN(secs)) return '0:00';
    const m = Math.floor(secs / 60);
    const s = Math.floor(secs % 60);
    return `${m}:${s < 10 ? '0' : ''}${s}`;
  };

  // Helper to render view icons
  const getViewIcon = (opt: MusicViewOption) => {
    switch (opt) {
      case 'Albums':
        return <Disc3 className="w-4 h-4" />;
      case 'Suggestions':
        return <Sparkles className="w-4 h-4" />;
      case 'Album artists':
        return <Users className="w-4 h-4" />;
      case 'Artists':
        return <User className="w-4 h-4" />;
      case 'Playlists':
        return <ListMusic className="w-4 h-4" />;
      case 'Songs':
        return <Music className="w-4 h-4" />;
      case 'Genres':
        return <Radio className="w-4 h-4" />;
      case 'Collections':
        return <Layers className="w-4 h-4" />;
    }
  };

  return (
    <div className="w-full my-4 select-none flex flex-col gap-5">
      {/* =========================================================================
          PAGE HEADER WITH EXACT JELLYFIN MUSIC VIEW OPTIONS MENU & TABS
         ========================================================================= */}
      <div className="flex flex-col gap-4 pb-3.5 border-b border-white/5">
        <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
          {/* Header Title with Active View Icon */}
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-2xl bg-gradient-to-br from-purple-500/20 to-indigo-500/20 border border-purple-500/30 flex items-center justify-center text-purple-400 shrink-0">
              {getViewIcon(currentView)}
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h1 className="text-xl sm:text-2xl font-bold tracking-tight text-white">
                  {drilledArtist ? drilledArtist : drilledGenre ? `${drilledGenre} Albums` : currentView}
                </h1>
                {/* View Dropdown Toggle Button */}
                <div className="relative" ref={viewMenuRef}>
                  <button
                    onClick={() => setIsViewMenuOpen(!isViewMenuOpen)}
                    className="flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-semibold bg-white/10 hover:bg-white/15 text-zinc-300 hover:text-white transition-all cursor-pointer border border-white/10"
                    title="Change Music View"
                    aria-expanded={isViewMenuOpen}
                  >
                    <span>View</span>
                    <ChevronDown className={`w-3.5 h-3.5 transition-transform duration-200 ${isViewMenuOpen ? 'rotate-180' : ''}`} />
                  </button>

                  {/* EXACT JELLYFIN VIEW OPTIONS POPOVER MENU (AS SHOWN IN USER SCREENSHOT) */}
                  {isViewMenuOpen && (
                    <div className="absolute left-0 mt-2 w-48 bg-[#121215] border border-white/10 rounded-xl shadow-2xl p-1.5 z-50 animate-in fade-in zoom-in-95 duration-150 backdrop-blur-xl">
                      <div className="text-[10px] font-mono uppercase tracking-wider text-zinc-500 px-3 py-1.5 border-b border-white/5 mb-1">
                        Music Views
                      </div>
                      {VIEW_OPTIONS.map((opt) => {
                        const isSelected = currentView === opt && !drilledArtist && !drilledGenre;
                        return (
                          <button
                            key={opt}
                            onClick={() => {
                              setCurrentView(opt);
                              setIsViewMenuOpen(false);
                            }}
                            className={`w-full flex items-center justify-between px-3.5 py-2 rounded-lg text-sm transition-all duration-150 cursor-pointer ${
                              isSelected
                                ? 'bg-[#5c5bf5] text-white font-semibold shadow-md'
                                : 'text-zinc-300 hover:text-white hover:bg-white/10 font-normal'
                            }`}
                          >
                            <span>{opt}</span>
                            {isSelected && <Check className="w-3.5 h-3.5 text-white" />}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              </div>

              {/* Subtitle count indicator */}
              <p className="text-xs text-zinc-400 mt-0.5">
                {currentView === 'Albums' && `${filteredAlbums.length} albums • High-resolution FLAC / audio direct play`}
                {currentView === 'Songs' && `${filteredSongs.length} tracks • Direct hardware audio streaming`}
                {currentView === 'Album artists' && `${activeArtistsList.length} album artists`}
                {currentView === 'Artists' && `${activeArtistsList.length} contributing artists`}
                {currentView === 'Genres' && `${genreCards.length} musical genres`}
                {currentView === 'Playlists' && `${playlists.length} playlists`}
                {currentView === 'Collections' && `${collections.length} music collections`}
                {currentView === 'Suggestions' && `Personalized music recommendations & discover shelves`}
              </p>
            </div>
          </div>

          {/* Right Controls: Search & Sort Bar */}
          <div className="flex items-center gap-2.5 flex-wrap">
            {/* Live Search */}
            <div className="relative flex items-center">
              <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-3 pointer-events-none" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder={`Search ${currentView.toLowerCase()}...`}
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
            {(currentView === 'Albums' || currentView === 'Songs') && (
              <div className="flex items-center gap-1 bg-white/5 border border-white/10 rounded-full px-3 py-1.5 text-xs text-zinc-300">
                <ArrowUpDown className="w-3 h-3 text-zinc-400" />
                <select
                  value={sortBy}
                  onChange={(e) => setSortBy(e.target.value as SortOption)}
                  className="bg-transparent text-white text-xs focus:outline-none cursor-pointer"
                >
                  <option value="artist-asc" className="bg-zinc-900 text-white">Artist (A-Z)</option>
                  <option value="title-asc" className="bg-zinc-900 text-white">Title (A-Z)</option>
                  <option value="year-desc" className="bg-zinc-900 text-white">Newest First</option>
                  <option value="year-asc" className="bg-zinc-900 text-white">Oldest First</option>
                  {currentView === 'Songs' && (
                    <option value="duration-desc" className="bg-zinc-900 text-white">Duration (Longest)</option>
                  )}
                </select>
              </div>
            )}
          </div>
        </div>

        {/* =========================================================================
            HORIZONTAL VIEW TABS STRIP (DESKTOP QUICK ACCESS)
           ========================================================================= */}
        <div className="flex items-center gap-1.5 overflow-x-auto pb-1 no-scrollbar text-xs">
          {VIEW_OPTIONS.map((opt) => {
            const isSelected = currentView === opt && !drilledArtist && !drilledGenre;
            return (
              <button
                key={opt}
                onClick={() => {
                  setCurrentView(opt);
                }}
                className={`flex items-center gap-2 px-3 py-1.5 rounded-full text-xs font-semibold whitespace-nowrap transition-all duration-150 cursor-pointer ${
                  isSelected
                    ? 'bg-[#5c5bf5] text-white shadow-md'
                    : 'bg-white/5 text-zinc-400 hover:text-white hover:bg-white/10 border border-white/5'
                }`}
              >
                {getViewIcon(opt)}
                <span>{opt}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* =========================================================================
          VIEW 1: ALBUMS (DEFAULT VIEW)
         ========================================================================= */}
      {currentView === 'Albums' && (
        <>
          {/* Genre Filter Pills Strip */}
          {availableGenres.length > 2 && !drilledArtist && !drilledGenre && (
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

          {/* Drilldown Back Button */}
          {(drilledArtist || drilledGenre) && (
            <div className="flex items-center justify-between bg-white/5 p-3 rounded-2xl border border-white/10">
              <button
                onClick={() => {
                  setDrilledArtist(null);
                  setDrilledGenre(null);
                }}
                className="flex items-center gap-2 text-xs font-semibold text-zinc-300 hover:text-white cursor-pointer"
              >
                <ArrowLeft className="w-4 h-4 text-purple-400" />
                <span>Back to {drilledArtist ? 'All Artists' : 'All Genres'}</span>
              </button>
              <div className="text-xs text-zinc-400">
                Showing {filteredAlbums.length} albums
              </div>
            </div>
          )}

          {/* Albums Grid */}
          {filteredAlbums.length === 0 ? (
            <div className="py-20 flex flex-col items-center justify-center text-center">
              <Disc3 className="w-10 h-10 text-zinc-600 mb-2" />
              <h3 className="text-base font-bold text-zinc-300">No albums found</h3>
              <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                Try searching for another artist or clearing the genre filter.
              </p>
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-4 py-2">
              {filteredAlbums.map((media) => {
                const navId = `album-${media.id}`;
                const isFocused = activeNavId === navId;

                return (
                  <div
                    key={media.id}
                    onClick={() => (onOpenDetails ? onOpenDetails(media) : onPlay(media))}
                    onContextMenu={(e) => openContextMenu(media, e)}
                    onMouseEnter={() => onSelectNav(navId)}
                    onMouseLeave={() => onSelectNav('')}
                    className="cursor-pointer group flex flex-col relative z-0 hover:z-10"
                  >
                    {/* Square Album Cover with rounded-[20px] */}
                    <div
                      className={`relative aspect-square w-full rounded-[20px] overflow-hidden bg-zinc-900 shadow-md transition-all duration-200 group-hover:shadow-2xl ${
                        isFocused
                          ? 'ring-2 ring-inset ring-white'
                          : 'group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80'
                      }`}
                    >
                      <img
                        src={media.posterUrl}
                        alt={media.title}
                        className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                        onError={(e) => {
                          (e.target as HTMLImageElement).src = media.backdropUrl;
                        }}
                      />

                      {/* Top Badge */}
                      <div className="absolute top-2.5 left-2.5 z-10 pointer-events-none">
                        <span className="px-2.5 py-0.5 rounded-full text-[10px] font-semibold bg-[#EDE4D3] text-black shadow-md tracking-tight">
                          Album
                        </span>
                      </div>

                      {/* Play Button Overlay */}
                      <div
                        onClick={(e) => {
                          e.stopPropagation();
                          onPlay(media);
                        }}
                        className="absolute inset-0 bg-black/35 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity duration-150 z-10"
                      >
                        <div className="w-12 h-12 rounded-full bg-white text-black flex items-center justify-center shadow-xl transform group-hover:scale-105 transition-transform">
                          <Play className="w-5 h-5 fill-current translate-x-0.5" />
                        </div>
                      </div>

                      {/* Year Tag */}
                      {media.year > 0 && (
                        <div className="absolute bottom-2.5 right-2.5 z-10">
                          <span className="px-1.5 py-0.5 rounded text-[9px] font-mono font-medium bg-black/80 backdrop-blur-md text-zinc-300 border border-white/10">
                            {media.year}
                          </span>
                        </div>
                      )}
                    </div>

                    {/* Metadata */}
                    <div className="mt-2 px-1">
                      <div className="text-xs sm:text-sm font-semibold text-white tracking-tight truncate group-hover:text-zinc-200">
                        {media.title}
                      </div>
                      <div className="text-xs text-zinc-400 font-normal truncate mt-0.5">
                        {media.albumArtist || 'Various Artists'}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}

      {/* =========================================================================
          VIEW 2: SUGGESTIONS (DISCOVERY SHELVES)
         ========================================================================= */}
      {currentView === 'Suggestions' && (
        <div className="flex flex-col gap-10">
          {/* Shelf 1: Recently Added in Music */}
          <section className="flex flex-col gap-3">
            <div className="flex items-center gap-2">
              <Sparkles className="w-4 h-4 text-purple-400" />
              <h2 className="text-base sm:text-lg font-bold text-white tracking-tight">
                Recently Added in Music
              </h2>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-4 py-2">
              {suggestions.recent.map((album) => (
                <div
                  key={`rec-${album.id}`}
                  onClick={() => (onOpenDetails ? onOpenDetails(album) : onPlay(album))}
                  className="cursor-pointer group flex flex-col"
                >
                  <div className="relative aspect-square rounded-[20px] overflow-hidden bg-zinc-900 group-hover:shadow-xl transition-all">
                    <img src={album.posterUrl} alt={album.title} className="w-full h-full object-cover group-hover:scale-105 transition-transform" />
                    <div
                      onClick={(e) => {
                        e.stopPropagation();
                        onPlay(album);
                      }}
                      className="absolute inset-0 bg-black/30 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
                    >
                      <div className="w-10 h-10 rounded-full bg-white text-black flex items-center justify-center shadow-lg">
                        <Play className="w-4 h-4 fill-current translate-x-0.5" />
                      </div>
                    </div>
                  </div>
                  <div className="mt-2 text-xs font-semibold text-white truncate">{album.title}</div>
                  <div className="text-[11px] text-zinc-400 truncate">{album.albumArtist}</div>
                </div>
              ))}
            </div>
          </section>

          {/* Shelf 2: Frequently Played / Top Rated */}
          {suggestions.topRated.length > 0 && (
            <section className="flex flex-col gap-3">
              <div className="flex items-center gap-2">
                <Disc3 className="w-4 h-4 text-amber-400" />
                <h2 className="text-base sm:text-lg font-bold text-white tracking-tight">
                  Top Rated Albums
                </h2>
              </div>
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-4 py-2">
                {suggestions.topRated.map((album) => (
                  <div
                    key={`top-${album.id}`}
                    onClick={() => (onOpenDetails ? onOpenDetails(album) : onPlay(album))}
                    className="cursor-pointer group flex flex-col"
                  >
                    <div className="relative aspect-square rounded-[20px] overflow-hidden bg-zinc-900 group-hover:shadow-xl transition-all">
                      <img src={album.posterUrl} alt={album.title} className="w-full h-full object-cover group-hover:scale-105 transition-transform" />
                      <div className="absolute top-2 left-2 bg-black/75 px-1.5 py-0.5 rounded text-[9px] font-mono text-amber-400 border border-amber-400/20">
                        ★ {album.communityRating?.toFixed(1)}
                      </div>
                    </div>
                    <div className="mt-2 text-xs font-semibold text-white truncate">{album.title}</div>
                    <div className="text-[11px] text-zinc-400 truncate">{album.albumArtist}</div>
                  </div>
                ))}
              </div>
            </section>
          )}

          {/* Shelf 3: Explore by Genre Chips */}
          <section className="flex flex-col gap-3">
            <div className="flex items-center gap-2">
              <Radio className="w-4 h-4 text-emerald-400" />
              <h2 className="text-base sm:text-lg font-bold text-white tracking-tight">
                Explore by Genre
              </h2>
            </div>
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
              {genreCards.slice(0, 12).map((gc) => (
                <button
                  key={gc.name}
                  onClick={() => {
                    setDrilledGenre(gc.name);
                    setCurrentView('Albums');
                  }}
                  className="flex items-center justify-between p-3.5 rounded-2xl bg-gradient-to-r from-purple-900/20 to-indigo-900/20 hover:from-purple-900/40 hover:to-indigo-900/40 border border-white/10 hover:border-white/30 text-left transition-all cursor-pointer"
                >
                  <span className="text-sm font-bold text-white truncate">{gc.name}</span>
                  <span className="text-xs text-zinc-400 font-mono shrink-0 ml-2">{gc.count}</span>
                </button>
              ))}
            </div>
          </section>
        </div>
      )}

      {/* =========================================================================
          VIEW 3 & 4: ALBUM ARTISTS & ARTISTS
         ========================================================================= */}
      {(currentView === 'Album artists' || currentView === 'Artists') && (
        <>
          {drilledArtist ? (
            /* Drilled Artist Albums View */
            <div className="flex flex-col gap-4">
              <div className="flex items-center justify-between bg-white/5 p-4 rounded-2xl border border-white/10">
                <button
                  onClick={() => setDrilledArtist(null)}
                  className="flex items-center gap-2 text-xs font-semibold text-zinc-300 hover:text-white cursor-pointer"
                >
                  <ArrowLeft className="w-4 h-4 text-purple-400" />
                  <span>Back to {currentView}</span>
                </button>
                <button
                  onClick={() => {
                    if (filteredAlbums.length > 0) onPlay(filteredAlbums[0]);
                  }}
                  className="flex items-center gap-2 px-4 py-1.5 rounded-full bg-white text-black text-xs font-bold hover:bg-zinc-200 cursor-pointer shadow-md"
                >
                  <Play className="w-3.5 h-3.5 fill-current" />
                  <span>Play All</span>
                </button>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-4 py-2">
                {filteredAlbums.map((album) => (
                  <div
                    key={album.id}
                    onClick={() => (onOpenDetails ? onOpenDetails(album) : onPlay(album))}
                    className="cursor-pointer group flex flex-col"
                  >
                    <div className="relative aspect-square rounded-[20px] overflow-hidden bg-zinc-900 group-hover:shadow-2xl transition-all">
                      <img src={album.posterUrl} alt={album.title} className="w-full h-full object-cover group-hover:scale-108 transition-transform" />
                      <div className="absolute inset-0 bg-black/35 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                        <div className="w-10 h-10 rounded-full bg-white text-black flex items-center justify-center shadow-lg">
                          <Play className="w-4 h-4 fill-current translate-x-0.5" />
                        </div>
                      </div>
                    </div>
                    <div className="mt-2 text-xs font-semibold text-white truncate">{album.title}</div>
                    <div className="text-[11px] text-zinc-400">{album.year || 'Album'}</div>
                  </div>
                ))}
              </div>
            </div>
          ) : (
            /* Artist Grid with Circular Avatars */
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-6 py-4">
              {activeArtistsList
                .filter((art) => !searchQuery || art.name.toLowerCase().includes(searchQuery.toLowerCase()))
                .map((art) => (
                  <div
                    key={art.name}
                    onClick={() => setDrilledArtist(art.name)}
                    className="cursor-pointer group flex flex-col items-center text-center p-3 rounded-2xl hover:bg-white/5 transition-all"
                  >
                    {/* Circular Artist Avatar */}
                    <div className="relative w-32 h-32 sm:w-36 sm:h-36 rounded-full overflow-hidden bg-zinc-800 shadow-lg border border-white/10 group-hover:border-purple-500/50 group-hover:shadow-purple-500/10 transition-all duration-300">
                      <img
                        src={art.posterUrl}
                        alt={art.name}
                        className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                        onError={(e) => {
                          (e.target as HTMLImageElement).src =
                            'data:image/svg+xml;utf8,<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 24 24" fill="none" stroke="%2371717a" stroke-width="1.5"><circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/></svg>';
                        }}
                      />
                      <div className="absolute inset-0 bg-black/25 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center">
                        <div className="w-10 h-10 rounded-full bg-white text-black flex items-center justify-center shadow-lg">
                          <Play className="w-4 h-4 fill-current translate-x-0.5" />
                        </div>
                      </div>
                    </div>

                    {/* Artist Title & Count */}
                    <div className="mt-3 w-full">
                      <div className="text-sm font-bold text-white truncate group-hover:text-purple-300 transition-colors">
                        {art.name}
                      </div>
                      <div className="text-xs text-zinc-400 font-medium mt-0.5">
                        {art.albumsCount} {art.albumsCount === 1 ? 'album' : 'albums'}
                      </div>
                    </div>
                  </div>
                ))}
            </div>
          )}
        </>
      )}

      {/* =========================================================================
          VIEW 5: PLAYLISTS
         ========================================================================= */}
      {currentView === 'Playlists' && (
        <div className="flex flex-col gap-4">
          {playlists.length === 0 && !isLoadingExtras ? (
            <div className="py-20 flex flex-col items-center justify-center text-center">
              <ListMusic className="w-12 h-12 text-zinc-600 mb-2" />
              <h3 className="text-base font-bold text-zinc-300">No playlists found</h3>
              <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                Create music playlists in your Jellyfin server to access and stream them directly here.
              </p>
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-4 py-2">
              {playlists.map((pl) => (
                <div
                  key={pl.id}
                  onClick={() => onPlay(pl)}
                  className="cursor-pointer group flex flex-col"
                >
                  <div className="relative aspect-square rounded-[20px] overflow-hidden bg-zinc-900 border border-white/10 group-hover:shadow-2xl transition-all">
                    <img src={pl.posterUrl} alt={pl.title} className="w-full h-full object-cover group-hover:scale-105 transition-transform" />
                    <div className="absolute inset-0 bg-black/35 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                      <div className="w-12 h-12 rounded-full bg-white text-black flex items-center justify-center shadow-xl">
                        <Play className="w-5 h-5 fill-current translate-x-0.5" />
                      </div>
                    </div>
                  </div>
                  <div className="mt-2 text-sm font-semibold text-white truncate">{pl.title}</div>
                  <div className="text-xs text-zinc-400">Playlist</div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* =========================================================================
          VIEW 6: SONGS (TABLE VIEW WITH DIRECT PLAY)
         ========================================================================= */}
      {currentView === 'Songs' && (
        <div className="flex flex-col gap-3">
          {isLoadingSongs ? (
            <div className="py-20 flex flex-col items-center justify-center text-center">
              <Loader2 className="w-8 h-8 animate-spin text-purple-400 mb-2" />
              <p className="text-xs font-mono text-zinc-400">Loading audio library tracks...</p>
            </div>
          ) : filteredSongs.length === 0 ? (
            <div className="py-20 flex flex-col items-center justify-center text-center">
              <Music className="w-10 h-10 text-zinc-600 mb-2" />
              <h3 className="text-base font-bold text-zinc-300">No tracks found</h3>
              <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                Ensure audio tracks are indexed in your Jellyfin music library.
              </p>
            </div>
          ) : (
            <div className="w-full overflow-x-auto rounded-2xl border border-white/5 bg-[#121215]">
              <table className="w-full text-left text-xs border-collapse">
                <thead>
                  <tr className="border-b border-white/10 text-zinc-400 uppercase font-mono text-[10px] tracking-wider">
                    <th className="py-3 px-4 w-12 text-center">#</th>
                    <th className="py-3 px-4">Title</th>
                    <th className="py-3 px-4 hidden md:table-cell">Artist</th>
                    <th className="py-3 px-4 hidden lg:table-cell">Album</th>
                    <th className="py-3 px-4 w-24 text-right">
                      <Clock className="w-3.5 h-3.5 inline text-zinc-400" />
                    </th>
                    <th className="py-3 px-4 w-16 text-center">Play</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-white/5">
                  {filteredSongs.map((track, idx) => (
                    <tr
                      key={track.id}
                      onClick={() => onPlay(track)}
                      onContextMenu={(e) => openContextMenu(track, e)}
                      className="hover:bg-white/5 group cursor-pointer transition-colors"
                    >
                      <td className="py-3 px-4 text-center font-mono text-zinc-500 group-hover:text-white">
                        {idx + 1}
                      </td>
                      <td className="py-3 px-4 font-semibold text-white">
                        <div className="flex items-center gap-3">
                          <div className="w-8 h-8 rounded-lg overflow-hidden bg-zinc-800 shrink-0 border border-white/10">
                            <img src={track.posterUrl} alt="" className="w-full h-full object-cover" />
                          </div>
                          <div className="truncate">
                            <div className="truncate group-hover:text-purple-300 transition-colors">
                              {track.title}
                            </div>
                            <div className="text-[11px] text-zinc-400 md:hidden truncate">
                              {track.albumArtist || 'Unknown Artist'}
                            </div>
                          </div>
                        </div>
                      </td>
                      <td className="py-3 px-4 text-zinc-300 hidden md:table-cell truncate">
                        {track.albumArtist || 'Unknown Artist'}
                      </td>
                      <td className="py-3 px-4 text-zinc-400 hidden lg:table-cell truncate">
                        {track.seriesTitle || 'Album Track'}
                      </td>
                      <td className="py-3 px-4 text-right font-mono text-zinc-400">
                        {formatTime(track.totalDurationSeconds || track.durationMinutes * 60)}
                      </td>
                      <td className="py-3 px-4 text-center">
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            onPlay(track);
                          }}
                          className="w-7 h-7 rounded-full bg-white/10 group-hover:bg-white group-hover:text-black text-white flex items-center justify-center transition-all mx-auto cursor-pointer"
                        >
                          <Play className="w-3.5 h-3.5 fill-current translate-x-0.2" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* =========================================================================
          VIEW 7: GENRES
         ========================================================================= */}
      {currentView === 'Genres' && (
        <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-4 py-2">
          {genreCards.map((gc) => (
            <div
              key={gc.name}
              onClick={() => {
                setDrilledGenre(gc.name);
                setCurrentView('Albums');
              }}
              className="cursor-pointer group relative aspect-video rounded-2xl overflow-hidden bg-gradient-to-br from-purple-900/60 to-indigo-950 border border-white/10 hover:border-purple-400/50 p-4 flex flex-col justify-between shadow-lg transition-all duration-200 group-hover:scale-102"
            >
              <div className="w-8 h-8 rounded-xl bg-white/10 flex items-center justify-center text-purple-300">
                <Radio className="w-4 h-4" />
              </div>
              <div>
                <h3 className="text-base font-bold text-white tracking-tight truncate group-hover:text-purple-200">
                  {gc.name}
                </h3>
                <p className="text-xs text-zinc-400 mt-0.5">
                  {gc.count} {gc.count === 1 ? 'album' : 'albums'}
                </p>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* =========================================================================
          VIEW 8: COLLECTIONS (BOXSETS)
         ========================================================================= */}
      {currentView === 'Collections' && (
        <div className="flex flex-col gap-4">
          {collections.length === 0 && !isLoadingExtras ? (
            <div className="py-20 flex flex-col items-center justify-center text-center">
              <Layers className="w-12 h-12 text-zinc-600 mb-2" />
              <h3 className="text-base font-bold text-zinc-300">No collections found</h3>
              <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                Create BoxSets or Collections in Jellyfin to group discographies and multi-disc collections.
              </p>
            </div>
          ) : (
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-4 py-2">
              {collections.map((col) => (
                <div
                  key={col.id}
                  onClick={() => onPlay(col)}
                  className="cursor-pointer group flex flex-col"
                >
                  <div className="relative aspect-square rounded-[20px] overflow-hidden bg-zinc-900 border border-white/10 group-hover:shadow-2xl transition-all">
                    <img src={col.posterUrl} alt={col.title} className="w-full h-full object-cover group-hover:scale-105 transition-transform" />
                  </div>
                  <div className="mt-2 text-sm font-semibold text-white truncate">{col.title}</div>
                  <div className="text-xs text-zinc-400">Collection</div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
};

export default MusicCatalogView;
