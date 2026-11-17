import React, { useState, useEffect, useCallback } from 'react';
import { Play, Check, Info, Star, Heart, ChevronLeft, ChevronRight } from 'lucide-react';
import { MediaItem } from '../types/media';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';

interface HeroMediaBannerProps {
  items?: MediaItem[];
  media?: MediaItem;
  onPlay: (media: MediaItem) => void;
  onOpenDetails?: (media: MediaItem) => void;
  onToggleWatched?: (media: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (media: MediaItem, nextFavorite: boolean) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
}

export const HeroMediaBanner: React.FC<HeroMediaBannerProps> = ({
  items,
  media,
  onPlay,
  onOpenDetails,
  onToggleWatched,
  onToggleFavorite,
  activeNavId,
  onSelectNav,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  // Normalize items array
  const bannerItems: MediaItem[] = React.useMemo(() => {
    if (items && items.length > 0) return items;
    if (media) return [media];
    return [];
  }, [items, media]);

  const [currentIndex, setCurrentIndex] = useState(0);
  const [isHovered, setIsHovered] = useState(false);

  // Keep index within bounds if bannerItems changes
  useEffect(() => {
    if (currentIndex >= bannerItems.length && bannerItems.length > 0) {
      setCurrentIndex(0);
    }
  }, [bannerItems.length, currentIndex]);

  // Auto-scroll cycle every 6 seconds when not hovered
  useEffect(() => {
    if (bannerItems.length <= 1 || isHovered) return;
    const timer = setInterval(() => {
      setCurrentIndex((prev) => (prev + 1) % bannerItems.length);
    }, 6000);
    return () => clearInterval(timer);
  }, [bannerItems.length, isHovered]);

  const handlePrev = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      setCurrentIndex((prev) => (prev - 1 + bannerItems.length) % bannerItems.length);
    },
    [bannerItems.length]
  );

  const handleNext = useCallback(
    (e: React.MouseEvent) => {
      e.stopPropagation();
      setCurrentIndex((prev) => (prev + 1) % bannerItems.length);
    },
    [bannerItems.length]
  );

  const handleSelectDot = useCallback((idx: number, e: React.MouseEvent) => {
    e.stopPropagation();
    setCurrentIndex(idx);
  }, []);

  const [logoFailed, setLogoFailed] = useState(false);

  if (bannerItems.length === 0) return null;

  const currentMedia = bannerItems[currentIndex] || bannerItems[0];
  const isSeries = currentMedia.mediaType === 'Series' || !!currentMedia.seriesTitle;

  useEffect(() => {
    setLogoFailed(false);
  }, [currentMedia.id]);

  // Metadata parts: e.g. "Movie • Drama • 1h 30m • 2026"
  const metaParts: string[] = [];
  metaParts.push(isSeries ? 'TV Series' : 'Movie');
  if (currentMedia.genres && currentMedia.genres.length > 0 && currentMedia.genres[0]) {
    metaParts.push(currentMedia.genres[0]);
  }
  if (currentMedia.durationMinutes > 0) {
    const hours = Math.floor(currentMedia.durationMinutes / 60);
    const mins = currentMedia.durationMinutes % 60;
    metaParts.push(hours > 0 ? `${hours}h ${mins}m` : `${mins}m`);
  }
  if (currentMedia.year) {
    metaParts.push(currentMedia.year.toString());
  }

  const ratingVal = currentMedia.communityRating ? currentMedia.communityRating.toFixed(1) : undefined;

  return (
    <div
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => {
        setIsHovered(false);
        onSelectNav('');
      }}
      onContextMenu={(e) => {
        if (currentMedia) openContextMenu(currentMedia, e);
      }}
      className="relative w-full mb-0 select-none overflow-hidden h-[calc(100vh-215px)] min-h-[640px] lg:min-h-[740px] xl:min-h-[820px] 2xl:min-h-[900px] max-h-[86vh] flex flex-col justify-end items-center pb-4 z-10 group/banner"
    >
      {/* Background Hero Backdrops with smooth crossfade */}
      <div className="absolute inset-0 pointer-events-none overflow-hidden">
        {bannerItems.map((item, idx) => {
          const isActive = idx === currentIndex;
          return (
            <div
              key={item.id}
              className={`absolute inset-0 transition-opacity duration-700 ease-in-out ${
                isActive ? 'opacity-100 z-0' : 'opacity-0 -z-10'
              }`}
            >
              <img
                src={item.backdropUrl || item.posterUrl}
                alt={item.title}
                className="w-full h-full object-cover object-[center_15%] opacity-100 scale-100"
              />
            </div>
          );
        })}

        {/* Soft top gradient to keep navigation bar completely legible */}
        <div className="absolute inset-x-0 top-0 h-32 bg-gradient-to-b from-[#0D0D0F]/80 via-[#0D0D0F]/30 to-transparent z-10 pointer-events-none" />
        {/* Seamless downward fade out directly into black background around bottom third */}
        <div className="absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-[#0D0D0F] via-[#0D0D0F]/70 via-25% to-transparent z-10 pointer-events-none" />
        {/* Subtle horizontal vignettes for depth on ultra-wide screens */}
        <div className="absolute inset-y-0 left-0 w-36 bg-gradient-to-r from-[#0D0D0F]/50 to-transparent z-10 pointer-events-none" />
        <div className="absolute inset-y-0 right-0 w-36 bg-gradient-to-l from-[#0D0D0F]/50 to-transparent z-10 pointer-events-none" />
      </div>

      {/* Manual Left/Prev Chevron Button */}
      {bannerItems.length > 1 && (
        <button
          type="button"
          onClick={handlePrev}
          className="absolute left-4 lg:left-8 top-1/2 -translate-y-1/2 z-30 w-11 h-11 lg:w-13 lg:h-13 rounded-full bg-black/50 hover:bg-white text-white hover:text-black backdrop-blur-md border border-white/20 hover:border-white flex items-center justify-center transition-all duration-200 hover:scale-110 active:scale-95 shadow-2xl cursor-pointer group/prev opacity-70 group-hover/banner:opacity-100"
          aria-label="Previous featured title"
          title="Previous title"
        >
          <ChevronLeft className="w-6 h-6 stroke-[2.5] -translate-x-0.5 group-hover/prev:-translate-x-1 transition-transform" />
        </button>
      )}

      {/* Manual Right/Next Chevron Button */}
      {bannerItems.length > 1 && (
        <button
          type="button"
          onClick={handleNext}
          className="absolute right-4 lg:right-8 top-1/2 -translate-y-1/2 z-30 w-11 h-11 lg:w-13 lg:h-13 rounded-full bg-black/50 hover:bg-white text-white hover:text-black backdrop-blur-md border border-white/20 hover:border-white flex items-center justify-center transition-all duration-200 hover:scale-110 active:scale-95 shadow-2xl cursor-pointer group/next opacity-70 group-hover/banner:opacity-100"
          aria-label="Next featured title"
          title="Next title"
        >
          <ChevronRight className="w-6 h-6 stroke-[2.5] translate-x-0.5 group-hover/next:translate-x-1 transition-transform" />
        </button>
      )}

      {/* Hero Content Stage: Centered directly matching reference image */}
      <div className="relative z-20 flex flex-col items-center text-center max-w-4xl px-4 pt-4 pb-2">
        {/* Episode / Season Tag if series */}
        {currentMedia.seriesTitle && (
          <div className="text-xs sm:text-sm font-bold tracking-widest text-zinc-300 uppercase mb-2">
            {currentMedia.seriesTitle}{' '}
            {currentMedia.seasonNumber
              ? `• S${currentMedia.seasonNumber.toString().padStart(2, '0')} E${(currentMedia.episodeNumber || 1).toString().padStart(2, '0')}`
              : ''}
          </div>
        )}

        {/* Title Logo (Fallback to Large Tracked Modern Title) */}
        {currentMedia.logoUrl && !logoFailed ? (
          <div className="flex justify-center mb-4 max-w-[340px] sm:max-w-[460px] lg:max-w-[540px]">
            <img
              src={currentMedia.logoUrl}
              alt={currentMedia.title}
              className="max-h-20 sm:max-h-28 lg:max-h-36 w-auto object-contain drop-shadow-[0_12px_24px_rgba(0,0,0,0.85)]"
              onError={() => setLogoFailed(true)}
            />
          </div>
        ) : (
          <h1 className="text-3xl sm:text-5xl lg:text-6xl 2xl:text-7xl font-black uppercase tracking-[0.24em] text-white drop-shadow-2xl leading-none mb-3">
            {currentMedia.title}
          </h1>
        )}

        {/* Subtitle Metadata Line: Movie • Drama • 1h 30m • 2026 */}
        <div className="flex items-center justify-center gap-2 text-xs sm:text-sm font-medium text-zinc-300 mb-3.5 flex-wrap">
          {metaParts.map((part, index) => (
            <React.Fragment key={index}>
              <span>{part}</span>
              {index < metaParts.length - 1 && (
                <span className="text-zinc-500 font-bold">•</span>
              )}
            </React.Fragment>
          ))}
        </div>

        {/* Badges Row: PG-13, RELEASED, IMDb 7.3 */}
        <div className="flex items-center justify-center gap-2 mb-4 flex-wrap">
          <span className="px-2.5 py-0.5 rounded text-[11px] font-bold border border-white/20 bg-black/50 backdrop-blur-md text-zinc-200 shadow-sm">
            {currentMedia.rating || 'PG-13'}
          </span>

          <span className="px-2.5 py-0.5 rounded text-[11px] font-bold border border-white/20 bg-black/50 backdrop-blur-md text-zinc-200 shadow-sm">
            RELEASED
          </span>

          {ratingVal && (
            <span className="px-2.5 py-0.5 rounded text-[11px] font-bold border border-white/20 bg-black/50 backdrop-blur-md text-amber-300 flex items-center gap-1 shadow-sm">
              <span className="text-white font-extrabold">IMDb</span>
              <Star className="w-2.5 h-2.5 fill-current" />
              <span>{ratingVal}</span>
            </span>
          )}

          {currentMedia.resolution && (
            <span className="px-2.5 py-0.5 rounded text-[11px] font-mono font-bold bg-white/10 text-zinc-300 border border-white/15 backdrop-blur-md">
              {currentMedia.resolution}
            </span>
          )}
        </div>

        {/* Clickable Pagination Indicator Dots */}
        {bannerItems.length > 1 && (
          <div className="flex items-center justify-center gap-2 mb-5 z-20">
            {bannerItems.map((item, idx) => {
              const isActive = idx === currentIndex;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={(e) => handleSelectDot(idx, e)}
                  className={`transition-all duration-300 rounded-full cursor-pointer p-0 border-0 ${
                    isActive
                      ? 'w-7 h-1.5 bg-white shadow-md'
                      : 'w-1.5 h-1.5 bg-white/40 hover:bg-white/80 hover:scale-125'
                  }`}
                  aria-label={`Jump to ${item.title}`}
                  title={item.title}
                />
              );
            })}
          </div>
        )}

        {/* Action Buttons Row: Distinct, highly responsive interactive buttons */}
        <div
          onMouseLeave={() => onSelectNav('')}
          className="flex items-center justify-center gap-3.5 flex-wrap z-20 pointer-events-auto mt-1"
        >
          {/* Universal Play Button */}
          <button
            type="button"
            onClick={() => onPlay(currentMedia)}
            onMouseEnter={() => onSelectNav('hero-play')}
            className={`px-8 py-3.5 rounded-full font-black text-xs uppercase tracking-wider flex items-center gap-2.5 transition-all duration-150 active:scale-95 cursor-pointer shadow-xl ${
              activeNavId === 'hero-play'
                ? 'bg-white text-black scale-105 ring-2 ring-inset ring-white shadow-white/30'
                : 'bg-white text-black hover:bg-zinc-200 hover:scale-105'
            }`}
            title="Play immediately in MPV"
            aria-label={`Play ${currentMedia.title} in MPV`}
          >
            <Play className="w-4 h-4 fill-current translate-x-0.5" />
            <span>PLAY</span>
          </button>

          {/* Details & Versions Button */}
          {onOpenDetails && (
            <button
              type="button"
              onClick={() => onOpenDetails(currentMedia)}
              onMouseEnter={() => onSelectNav('hero-details')}
              className={`px-6 py-3.5 rounded-full font-bold text-xs tracking-wide flex items-center gap-2 backdrop-blur-md border transition-all duration-150 hover:scale-105 active:scale-95 cursor-pointer shadow-lg ${
                activeNavId === 'hero-details'
                  ? 'bg-white text-black border-white scale-105 ring-2 ring-inset ring-white'
                  : 'bg-black/60 hover:bg-white hover:text-black text-white border-white/20 hover:border-white hover:shadow-white/10'
              }`}
              title="Open full movie details, file versions, audio and subtitles"
              aria-label={`Details and versions for ${currentMedia.title}`}
            >
              <Info className="w-4 h-4" />
              <span>Details & Versions</span>
            </button>
          )}

          {/* Mark as Watched Toggle */}
          {onToggleWatched && (
            <button
              type="button"
              onClick={() => onToggleWatched(currentMedia, !currentMedia.isPlayed)}
              onMouseEnter={() => onSelectNav('hero-watched')}
              className={`px-5 py-3.5 rounded-full text-xs font-bold flex items-center gap-2 border transition-all duration-150 hover:scale-105 active:scale-95 cursor-pointer shadow-lg backdrop-blur-md ${
                currentMedia.isPlayed
                  ? 'bg-emerald-500/25 border-emerald-500 text-emerald-300 hover:bg-emerald-500/35'
                  : activeNavId === 'hero-watched'
                  ? 'bg-white/20 border-white text-white scale-105'
                  : 'bg-black/60 border-white/20 hover:border-emerald-400/80 text-zinc-300 hover:text-white'
              }`}
              title={currentMedia.isPlayed ? 'Watched (click to mark unwatched)' : 'Mark as Watched'}
              aria-label={currentMedia.isPlayed ? 'Mark unwatched' : 'Mark as watched'}
            >
              <span
                className={`w-4 h-4 rounded-full flex items-center justify-center transition-colors ${
                  currentMedia.isPlayed
                    ? 'bg-emerald-500 text-black'
                    : 'border border-zinc-400 text-transparent'
                }`}
              >
                <Check className="w-2.5 h-2.5 stroke-[3]" />
              </span>
              <span>{currentMedia.isPlayed ? 'Watched' : 'Mark Watched'}</span>
            </button>
          )}

          {/* Favorite Toggle */}
          {onToggleFavorite && (
            <button
              type="button"
              onClick={() => onToggleFavorite(currentMedia, !currentMedia.isFavorite)}
              onMouseEnter={() => onSelectNav('hero-favorite')}
              className={`px-5 py-3.5 rounded-full text-xs font-bold flex items-center gap-2 border transition-all duration-150 hover:scale-105 active:scale-95 cursor-pointer shadow-lg backdrop-blur-md ${
                currentMedia.isFavorite
                  ? 'bg-rose-500/25 border-rose-500 text-rose-300 hover:bg-rose-500/35'
                  : activeNavId === 'hero-favorite'
                  ? 'bg-white/20 border-white text-white scale-105'
                  : 'bg-black/60 border-white/20 hover:border-rose-400/80 text-zinc-300 hover:text-rose-300'
              }`}
              title={currentMedia.isFavorite ? 'In Favorites (click to remove)' : 'Add to Favorites'}
              aria-label={currentMedia.isFavorite ? 'Remove from favorites' : 'Add to favorites'}
            >
              <Heart
                className={`w-4 h-4 ${
                  currentMedia.isFavorite ? 'fill-current text-rose-400' : 'text-zinc-400'
                }`}
              />
              <span>{currentMedia.isFavorite ? 'Favorited' : 'Favorite'}</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
};

export default HeroMediaBanner;
