import React, { useState, useMemo } from 'react';
import { Play, Search, Video, X, Check, Heart } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface YouTubeCatalogViewProps {
  videos: MediaItem[];
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
  isLoading?: boolean;
}

export const YouTubeCatalogView: React.FC<YouTubeCatalogViewProps> = ({
  videos,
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

  const filteredVideos = useMemo(() => {
    let result = [...videos];

    if (searchQuery.trim()) {
      const q = searchQuery.toLowerCase().trim();
      result = result.filter(
        (m) =>
          m.title.toLowerCase().includes(q) ||
          (m.overview && m.overview.toLowerCase().includes(q))
      );
    }

    result.sort((a, b) => a.title.localeCompare(b.title));
    return result;
  }, [videos, searchQuery]);

  return (
    <div className="w-full my-4 select-none flex flex-col gap-5">
      {/* Page Title & Controls Strip */}
      <div className="flex flex-col md:flex-row md:items-center justify-between gap-4 pb-3.5 border-b border-white/5">
        <div>
          <div className="flex items-center gap-2">
            <Video className="w-5 h-5 text-red-500" />
            <h1 className="text-xl sm:text-2xl font-bold tracking-tight text-white">
              YouTube Archive
            </h1>
          </div>
          <p className="text-xs text-zinc-400 mt-0.5">
            {filteredVideos.length} videos • Direct MPV hardware streaming
          </p>
        </div>

        {/* Search Input */}
        <div className="relative flex items-center">
          <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-3 pointer-events-none" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Search YouTube videos..."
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
      </div>

      {/* Videos 16:9 Grid with direct-fit rounded-[20px] */}
      {filteredVideos.length === 0 ? (
        <div className="py-20 flex flex-col items-center justify-center text-center">
          <Video className="w-10 h-10 text-zinc-600 mb-2" />
          <h3 className="text-base font-bold text-zinc-300">No YouTube videos found</h3>
          <p className="text-xs text-zinc-500 mt-1 max-w-sm">
            Try clearing the search query.
          </p>
        </div>
      ) : (
        <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-5 gap-4 py-3 px-1">
          {filteredVideos.map((media) => {
            const navId = `youtube-${media.id}`;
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
                {/* 16:9 Widescreen Thumbnail Frame with rounded-[20px] */}
                <div
                  className={`relative aspect-video w-full rounded-[20px] overflow-hidden bg-zinc-900 shadow-md transition-all duration-200 group-hover:shadow-2xl ${
                    isFocused
                      ? 'ring-2 ring-inset ring-white'
                      : 'group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80'
                  }`}
                >
                  <img
                    src={media.backdropUrl || media.posterUrl}
                    alt={media.title}
                    className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                    onError={(e) => {
                      (e.target as HTMLImageElement).src = media.posterUrl;
                    }}
                  />

                  {/* Play Button Overlay: touch target is only the middle button; thumbnail clicks go to details page */}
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

                  {/* Top Badge: Soft Light Pill */}
                  <div className="absolute top-2.5 left-2.5 z-10 pointer-events-none">
                    <span className="px-2.5 py-0.5 rounded-full text-[10px] font-semibold bg-[#EDE4D3] text-black shadow-md tracking-tight">
                      YouTube
                    </span>
                  </div>

                  {/* Direct Action Buttons: Heart Favorite & Watched Check */}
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

                  {/* Duration Tag */}
                  {media.durationMinutes > 0 && (
                    <div className="absolute bottom-2.5 right-2.5 z-10">
                      <span className="px-1.5 py-0.5 rounded text-[9px] font-mono font-medium bg-black/80 backdrop-blur-md text-zinc-300 border border-white/10">
                        {media.durationMinutes}m
                      </span>
                    </div>
                  )}
                </div>

                {/* Metadata outside beneath */}
                <div className="mt-2 px-1">
                  <div className="text-xs sm:text-sm font-semibold text-white tracking-tight line-clamp-2 group-hover:text-zinc-200">
                    {media.title}
                  </div>
                  <div className="text-xs text-zinc-400 font-normal mt-0.5">
                    YouTube Video
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

export default YouTubeCatalogView;
