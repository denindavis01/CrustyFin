import React, { useRef, useState, useEffect } from 'react';
import { Play, ChevronLeft, ChevronRight, Check, Star, Heart } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface RecentlyAddedFeedProps {
  title?: string;
  icon?: React.ReactNode;
  items: MediaItem[];
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
}

export const RecentlyAddedFeed: React.FC<RecentlyAddedFeedProps> = ({
  title = 'Recently Added',
  icon,
  items,
  onPlay,
  onOpenDetails,
  onToggleWatched,
  onToggleFavorite,
  activeNavId,
  onSelectNav,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const [canScrollLeft, setCanScrollLeft] = useState(false);
  const [canScrollRight, setCanScrollRight] = useState(true);

  const checkScroll = () => {
    if (scrollContainerRef.current) {
      const { scrollLeft, scrollWidth, clientWidth } = scrollContainerRef.current;
      setCanScrollLeft(scrollLeft > 10);
      setCanScrollRight(scrollLeft + clientWidth < scrollWidth - 10);
    }
  };

  useEffect(() => {
    checkScroll();
    window.addEventListener('resize', checkScroll);
    return () => window.removeEventListener('resize', checkScroll);
  }, [items]);

  const scrollLeft = () => {
    if (scrollContainerRef.current) {
      const scrollAmount = scrollContainerRef.current.clientWidth * 0.8;
      scrollContainerRef.current.scrollBy({ left: -scrollAmount, behavior: 'smooth' });
    }
  };

  const scrollRight = () => {
    if (scrollContainerRef.current) {
      const scrollAmount = scrollContainerRef.current.clientWidth * 0.8;
      scrollContainerRef.current.scrollBy({ left: scrollAmount, behavior: 'smooth' });
    }
  };

  if (!items || items.length === 0) return null;

  return (
    <div className="w-full my-6 select-none animate-in fade-in duration-300">
      {/* Section Header */}
      <div className="flex items-center justify-between pb-3.5">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-2">
            {icon}
            <h2 className="text-base sm:text-lg font-bold text-white tracking-tight">
              {title}
            </h2>
          </div>
        </div>

        {/* Carousel Navigation Buttons */}
        <div className="flex items-center gap-2">
          {canScrollLeft && (
            <button
              onClick={scrollLeft}
              className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 text-zinc-300 hover:text-white flex items-center justify-center transition-colors cursor-pointer active:scale-95"
              aria-label="Scroll previous"
              title="Previous"
            >
              <ChevronLeft className="w-4 h-4" />
            </button>
          )}

          <button
            onClick={scrollRight}
            disabled={!canScrollRight}
            className={`w-7 h-7 rounded-full flex items-center justify-center transition-colors ${
              canScrollRight
                ? 'bg-white/10 hover:bg-white/20 text-zinc-300 hover:text-white cursor-pointer active:scale-95'
                : 'bg-white/5 text-zinc-600 cursor-not-allowed opacity-40'
            }`}
            aria-label="Scroll next"
            title="Next"
          >
            <ChevronRight className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Horizontal Carousel Track - Sized proportionally identical to the Explore grid */}
      <div
        ref={scrollContainerRef}
        onScroll={checkScroll}
        className="flex items-stretch gap-4 overflow-x-auto no-scrollbar py-3 px-1 scroll-smooth"
      >
        {items.map((media) => {
          const navId = `recent-${media.id}`;
          const isFocused = activeNavId === navId;
          const isSeries = media.mediaType === 'Series' || (!media.mediaType && Boolean(media.seriesTitle));
          const ratingScore = media.communityRating ? media.communityRating.toFixed(1) : undefined;

          return (
            <div
              key={media.id}
              onClick={() => (onOpenDetails ? onOpenDetails(media) : onPlay(media))}
              onContextMenu={(e) => openContextMenu(media, e)}
              onMouseEnter={() => onSelectNav(navId)}
              onMouseLeave={() => onSelectNav('')}
              className="w-[calc((100%-1rem)/2)] sm:w-[calc((100%-2*1rem)/3)] md:w-[calc((100%-3*1rem)/4)] lg:w-[calc((100%-4*1rem)/5)] xl:w-[calc((100%-5*1rem)/6)] 2xl:w-[calc((100%-6*1rem)/7)] shrink-0 cursor-pointer group flex flex-col relative z-0 hover:z-10"
            >
              {/* Poster Card */}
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

                {/* Direct Action Buttons: Heart Favorite & Watched Check */}
                <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 z-20">
                  {onToggleFavorite && (
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        onToggleFavorite(media, !media.isFavorite);
                      }}
                      className={`w-6 h-6 rounded-full flex items-center justify-center transition-all shadow-md cursor-pointer ${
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
                      className={`w-6 h-6 rounded-full flex items-center justify-center transition-all shadow-md cursor-pointer ${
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
                    title="Play"
                    aria-label={`Play ${media.title}`}
                  >
                    <Play className="w-5 h-5 fill-current translate-x-0.5" />
                  </button>
                </div>

                {/* Lower Inside Vignette with Genre & Rating */}
                <div className="absolute inset-x-0 bottom-0 pt-10 pb-2.5 px-3 bg-gradient-to-t from-black/90 via-black/50 to-transparent flex flex-col justify-end pointer-events-none z-10">
                  <div className="flex items-center justify-center gap-1 text-[11px] font-semibold text-zinc-200">
                    <span>{media.genres?.[0] || (isSeries ? 'Series' : 'Movie')}</span>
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

              {/* Title & Year outside beneath poster */}
              <div className="mt-2 px-1">
                <div className="text-xs sm:text-sm font-semibold text-white tracking-tight truncate group-hover:text-zinc-200">
                  {media.title}
                </div>
                <div className="text-xs text-zinc-400 font-normal mt-0.5 flex items-center gap-1.5">
                  <span>{media.year || '2026'}</span>
                  {media.resolution && (
                    <>
                      <span className="text-zinc-600">•</span>
                      <span className="text-[10px] font-mono text-zinc-500 uppercase">{media.resolution}</span>
                    </>
                  )}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};

export default RecentlyAddedFeed;
