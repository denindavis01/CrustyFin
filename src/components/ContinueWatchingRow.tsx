import React from 'react';
import { Play, Check, ChevronRight, Heart } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface ContinueWatchingRowProps {
  items: MediaItem[];
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
}

export const ContinueWatchingRow: React.FC<ContinueWatchingRowProps> = ({
  items,
  onPlay,
  onOpenDetails,
  onToggleWatched,
  onToggleFavorite,
  activeNavId,
  onSelectNav,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  const validItems = items.filter(
    (media) => media.mediaType !== 'Series' && media.mediaType !== 'Season'
  );

  if (!validItems || validItems.length === 0) return null;

  return (
    <div className="w-full mt-1 mb-4 select-none">
      {/* Reference Section Header */}
      <div className="flex items-center justify-between pb-2">
        <div className="flex items-center gap-3">
          <h2 className="text-base sm:text-lg font-bold text-white tracking-tight">
            Continue Watching
          </h2>
        </div>

        <div className="w-7 h-7 rounded-full bg-white/10 text-zinc-300 flex items-center justify-center">
          <ChevronRight className="w-4 h-4" />
        </div>
      </div>

      {/* Horizontal Cards Shelf */}
      <div className="flex gap-4 overflow-x-auto py-1.5 px-1 no-scrollbar scroll-smooth">
        {validItems.map((media) => {
          const navId = `continue-${media.id}`;
          const isFocused = activeNavId === navId;
          const pos = media.playbackPositionSeconds || 0;
          const total = media.totalDurationSeconds || media.durationMinutes * 60;
          const percent = total > 0 ? Math.min(100, Math.round((pos / total) * 100)) : 0;
          const minutesLeft = Math.max(1, Math.round((total - pos) / 60));
          const isEpisode = media.mediaType === 'Episode' || !!media.seriesTitle;

          // Jellyfin Desktop App clean titles hierarchy:
          // Episode: Main line is Series Name, Subtitle is S{Season}:E{Episode} - {Episode Title}
          // Movie: Main line is Movie Title, Subtitle is Year
          const mainTitle = isEpisode ? (media.seriesTitle || media.title) : media.title;
          let subTitle = '';
          if (isEpisode) {
            const sNum = media.seasonNumber;
            const eNum = media.episodeNumber;
            if (sNum !== undefined && eNum !== undefined) {
              subTitle = `S${sNum}:E${eNum} - ${media.title}`;
            } else if (eNum !== undefined) {
              subTitle = `E${eNum} - ${media.title}`;
            } else {
              subTitle = media.title;
            }
          } else if (media.year) {
            subTitle = `${media.year}`;
          }

          const cardImage = isEpisode
            ? (media.thumbUrl || media.posterUrl || media.backdropUrl)
            : (media.thumbUrl || media.backdropUrl || media.posterUrl);

          return (
            <div
              key={media.id}
              onClick={() => (onOpenDetails ? onOpenDetails(media) : onPlay(media))}
              onContextMenu={(e) => openContextMenu(media, e)}
              onMouseEnter={() => onSelectNav(navId)}
              onMouseLeave={() => onSelectNav('')}
              className="cursor-pointer group flex flex-col shrink-0 w-[280px] sm:w-[320px] md:w-[360px] relative z-0 hover:z-10"
            >
              {/* Direct Fit Thumbnail Frame with rounded-[20px] */}
              <div
                className={`relative aspect-video w-full rounded-[20px] overflow-hidden bg-zinc-900 shadow-md transition-all duration-200 group-hover:shadow-2xl ${
                  isFocused
                    ? 'ring-2 ring-inset ring-white'
                    : 'group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80'
                }`}
              >
                <img
                  src={cardImage}
                  alt={mainTitle}
                  className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                  onError={(e) => {
                    const img = e.target as HTMLImageElement;
                    if (isEpisode && img.src !== media.posterUrl && media.posterUrl) {
                      img.src = media.posterUrl;
                    } else if (img.src !== media.backdropUrl && media.backdropUrl) {
                      img.src = media.backdropUrl;
                    }
                  }}
                />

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

                {/* Play Button Overlay on Hover */}
                <div className="absolute inset-0 bg-black/35 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity duration-150 pointer-events-none z-10">
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onPlay(media);
                    }}
                    className="pointer-events-auto w-11 h-11 rounded-full bg-white text-black flex items-center justify-center shadow-xl transform group-hover:scale-105 active:scale-95 hover:bg-zinc-200 transition-all cursor-pointer"
                    title="Play in MPV"
                    aria-label={`Play ${mainTitle} in MPV`}
                  >
                    <Play className="w-5 h-5 fill-current translate-x-0.5" />
                  </button>
                </div>

                {/* Progress bar and time left inside bottom */}
                <div className="absolute inset-x-0 bottom-0 p-3 bg-gradient-to-t from-black/90 via-black/40 to-transparent flex flex-col justify-end pointer-events-none z-10">
                  <div className="flex items-center justify-between text-[10px] font-mono text-zinc-300 mb-1.5 font-medium">
                    <span>{minutesLeft}m left</span>
                    <span className="text-zinc-400">{percent}%</span>
                  </div>
                  <div className="w-full h-1 bg-white/20 rounded-full overflow-hidden">
                    <div
                      className="h-full bg-white rounded-full transition-all duration-300"
                      style={{ width: `${percent}%` }}
                    />
                  </div>
                </div>
              </div>

              {/* Title & Subtitle beneath card (Jellyfin desktop app style) */}
              <div className="mt-2.5 px-1">
                <div className="text-xs sm:text-sm font-semibold text-white tracking-tight truncate group-hover:text-zinc-200">
                  {mainTitle}
                </div>
                {subTitle && (
                  <div className="text-xs text-zinc-400 font-normal mt-0.5 truncate">
                    {subTitle}
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};

export default ContinueWatchingRow;
