import React, { useState, useEffect, useRef, useMemo } from 'react';
import { Search, X, Play, Info, Film, Tv, Video, Star, Clock } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface QuickSearchModalProps {
  isOpen: boolean;
  onClose: () => void;
  movies: MediaItem[];
  shows: MediaItem[];
  youtube: MediaItem[];
  onPlay: (media: MediaItem) => void;
  onOpenDetails: (media: MediaItem) => void;
}

export const QuickSearchModal: React.FC<QuickSearchModalProps> = ({
  isOpen,
  onClose,
  movies,
  shows,
  youtube,
  onPlay,
  onOpenDetails,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  // Auto-focus input when opened
  useEffect(() => {
    if (isOpen) {
      setQuery('');
      setSelectedIndex(0);
      setTimeout(() => inputRef.current?.focus(), 50);
    }
  }, [isOpen]);

  // Combine and filter results
  const results = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];

    const matches = (item: MediaItem) => {
      return (
        item.title?.toLowerCase().includes(q) ||
        item.seriesTitle?.toLowerCase().includes(q) ||
        item.originalTitle?.toLowerCase().includes(q) ||
        item.genres?.some((g) => g.toLowerCase().includes(q))
      );
    };

    const matchedMovies = movies.filter(matches).slice(0, 8);
    const matchedShows = shows.filter(matches).slice(0, 6);
    const matchedYouTube = youtube.filter(matches).slice(0, 4);

    return [...matchedMovies, ...matchedShows, ...matchedYouTube];
  }, [query, movies, shows, youtube]);

  // Keyboard navigation
  useEffect(() => {
    if (!isOpen) return;

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSelectedIndex((prev) => (prev < results.length - 1 ? prev + 1 : prev));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSelectedIndex((prev) => (prev > 0 ? prev - 1 : 0));
      } else if (e.key === 'Enter') {
        if (results[selectedIndex]) {
          e.preventDefault();
          onPlay(results[selectedIndex]);
          onClose();
        }
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, results, selectedIndex, onPlay, onClose]);

  if (!isOpen) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center pt-16 sm:pt-24 p-4 bg-black/80 backdrop-blur-md select-none animate-in fade-in duration-150">
      <div className="bg-[#17171A] border border-white/15 rounded-2xl w-full max-w-2xl overflow-hidden shadow-2xl flex flex-col">
        {/* Search Header Input */}
        <div className="flex items-center gap-3 px-5 py-3.5 border-b border-white/10 bg-[#121214]">
          <Search className="w-5 h-5 text-zinc-400 shrink-0" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIndex(0);
            }}
            placeholder="Search movies, shows, anime, YouTube, genres..."
            className="flex-1 bg-transparent text-white placeholder-zinc-500 text-sm focus:outline-none font-medium"
          />
          {query && (
            <button
              onClick={() => setQuery('')}
              className="p-1 rounded-full text-zinc-400 hover:text-white"
            >
              <X className="w-4 h-4" />
            </button>
          )}
          <kbd className="hidden sm:inline-block px-2 py-0.5 rounded bg-zinc-800 text-zinc-400 text-[10px] font-mono border border-white/10">
            ESC
          </kbd>
        </div>

        {/* Results List */}
        <div className="max-h-[60vh] overflow-y-auto no-scrollbar p-2">
          {query.trim() === '' ? (
            <div className="py-12 text-center text-zinc-500 text-xs font-mono">
              Type to search across your Jellyfin server libraries...
            </div>
          ) : results.length === 0 ? (
            <div className="py-12 text-center text-zinc-500 text-xs font-mono">
              No results found for "{query}".
            </div>
          ) : (
            <div className="flex flex-col gap-1">
              {results.map((item, idx) => {
                const isSelected = selectedIndex === idx;
                const isSeries = item.mediaType === 'Series' || !!item.seriesTitle;
                const isVideo = item.mediaType === 'Video';

                return (
                  <div
                    key={item.id}
                    onClick={() => {
                      onOpenDetails(item);
                      onClose();
                    }}
                    onContextMenu={(e) => openContextMenu(item, e)}
                    onMouseEnter={() => setSelectedIndex(idx)}
                    className={`flex items-center justify-between p-2.5 rounded-xl cursor-pointer transition-all ${
                      isSelected
                        ? 'bg-white/10 text-white shadow-sm'
                        : 'hover:bg-white/5 text-zinc-300'
                    }`}
                  >
                    {/* Left: Thumbnail & Details */}
                    <div className="flex items-center gap-3 min-w-0">
                      <div className="w-12 h-16 rounded-lg overflow-hidden bg-zinc-900 shrink-0 border border-white/10">
                        <img
                          src={item.posterUrl}
                          alt={item.title}
                          className="w-full h-full object-cover"
                          onError={(e) => {
                            (e.target as HTMLImageElement).src = item.backdropUrl;
                          }}
                        />
                      </div>

                      <div className="min-w-0">
                        <div className="flex items-center gap-2 mb-0.5">
                          <span
                            className={`px-1.5 py-0.5 rounded text-[9px] font-black uppercase tracking-wider flex items-center gap-1 ${
                              isSeries
                                ? 'bg-orange-500/20 text-orange-300'
                                : isVideo
                                ? 'bg-red-500/20 text-red-300'
                                : 'bg-blue-500/20 text-blue-300'
                            }`}
                          >
                            {isSeries ? (
                              <Tv className="w-2.5 h-2.5" />
                            ) : isVideo ? (
                              <Video className="w-2.5 h-2.5" />
                            ) : (
                              <Film className="w-2.5 h-2.5" />
                            )}
                            <span>{isSeries ? 'Series' : isVideo ? 'YouTube' : 'Movie'}</span>
                          </span>

                          {item.year && (
                            <span className="text-[11px] font-mono text-zinc-400">
                              {item.year}
                            </span>
                          )}

                          {item.communityRating && (
                            <span className="flex items-center gap-0.5 text-[10px] font-mono font-bold text-amber-400">
                              <Star className="w-2.5 h-2.5 fill-current" />
                              {item.communityRating.toFixed(1)}
                            </span>
                          )}
                        </div>

                        <div className="font-bold text-sm text-white truncate">
                          {item.title}
                        </div>

                        {item.genres && item.genres.length > 0 && (
                          <div className="text-[11px] text-zinc-400 truncate mt-0.5">
                            {item.genres.slice(0, 3).join(' • ')}
                          </div>
                        )}
                      </div>
                    </div>

                    {/* Right: Quick Play Button */}
                    <div className="flex items-center gap-2 shrink-0 ml-4">
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          onPlay(item);
                          onClose();
                        }}
                        className="px-3.5 py-1.5 rounded-full text-xs font-bold bg-white text-black hover:bg-zinc-200 flex items-center gap-1.5 shadow transition-transform active:scale-95"
                      >
                        <Play className="w-3 h-3 fill-current translate-x-0.5" />
                        <span>Play</span>
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Footer shortcuts */}
        <div className="px-5 py-2.5 bg-[#101012] border-t border-white/5 flex items-center justify-between text-[11px] font-mono text-zinc-400">
          <div className="flex items-center gap-3">
            <span>[↑↓] Navigate</span>
            <span>[Enter] Play</span>
            <span>[Click] Details</span>
          </div>
          <span>{results.length} matches</span>
        </div>
      </div>
    </div>
  );
};

export default QuickSearchModal;
