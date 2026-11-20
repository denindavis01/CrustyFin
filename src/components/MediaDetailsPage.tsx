import React, { useState, useEffect, useMemo, useRef } from 'react';
import {
  Play,
  Check,
  Tv,
  Film,
  Music,
  Video,
  Clock,
  Calendar,
  Layers,
  Volume2,
  Subtitles,
  FileVideo,
  Loader2,
  Disc3,
  Star,
  HardDrive,
  Heart,
  Image as ImageIcon,
  MoreVertical,
  Copy,
  RotateCw,
  Info,
} from 'lucide-react';
import { EditImagesModal } from './EditImagesModal';
import { MediaInfoModal } from './MediaInfoModal';
import { useMediaContextMenu } from '../context/MediaContextMenuContext';
import {
  MediaItem,
  MediaSourceItem,
  MediaStreamTrack,
  SeasonItem,
  CastMember,
} from '../types/media';
import {
  JellyfinSession,
  fetchItemDetails,
  fetchShowSeasons,
  fetchSeasonEpisodes,
  refreshItemMetadata,
  PlaybackOptions,
  getUserMediaPreferences,
  selectPreferredAudioTrack,
  detectNativeLanguageCodes,
} from '../services/jellyfinApi';

interface MediaDetailsPageProps {
  media: MediaItem;
  session: JellyfinSession | null;
  onBack: () => void;
  onPlay: (media: MediaItem, options?: PlaybackOptions) => void;
  onToggleWatched: (item: MediaItem, nextPlayed: boolean) => void;
  onToggleFavorite?: (item: MediaItem, nextFavorite: boolean) => void;
  onSelectMedia?: (media: MediaItem) => void;
}

function formatBytes(bytes?: number): string {
  if (!bytes || bytes === 0) return '';
  const gb = bytes / (1024 * 1024 * 1024);
  if (gb >= 1) return `${gb.toFixed(1)} GB`;
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(0)} MB`;
}

function formatBitrate(bps?: number): string {
  if (!bps || bps === 0) return '';
  const mbps = bps / 1000000;
  return `${mbps.toFixed(1)} Mbps`;
}

function formatEndsAt(durationMinutes?: number): string {
  if (!durationMinutes || durationMinutes <= 0) return '';
  const now = new Date();
  const end = new Date(now.getTime() + durationMinutes * 60 * 1000);
  let hours = end.getHours();
  const minutes = end.getMinutes();
  const ampm = hours >= 12 ? 'pm' : 'am';
  hours = hours % 12;
  hours = hours ? hours : 12;
  const minsStr = minutes < 10 ? `0${minutes}` : `${minutes}`;
  return `Ends at ${hours}:${minsStr} ${ampm}`;
}

export const MediaDetailsPage: React.FC<MediaDetailsPageProps> = ({
  media,
  session,
  onBack,
  onPlay,
  onToggleWatched,
  onToggleFavorite,
  onSelectMedia,
}) => {
  const { openContextMenu } = useMediaContextMenu();
  const [detailedItem, setDetailedItem] = useState<MediaItem>(media);
  const [isLoadingDetails, setIsLoadingDetails] = useState<boolean>(true);

  // TV Series Seasons and Episodes
  const [seasons, setSeasons] = useState<SeasonItem[]>([]);
  const [selectedSeasonId, setSelectedSeasonId] = useState<string | null>(null);
  const [episodes, setEpisodes] = useState<MediaItem[]>([]);
  const [isLoadingEpisodes, setIsLoadingEpisodes] = useState<boolean>(false);

  // Multiple MediaSources / Versions (e.g. 4K Remux vs 4K Compressed)
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);

  // Audio and Subtitle track selection
  const [selectedAudioIndex, setSelectedAudioIndex] = useState<number | undefined>(undefined);
  const [selectedSubIndex, setSelectedSubIndex] = useState<number | undefined>(undefined);
  const [logoFailed, setLogoFailed] = useState(false);
  const [isEditImagesOpen, setIsEditImagesOpen] = useState(false);
  const [seasonForImageEdit, setSeasonForImageEdit] = useState<SeasonItem | null>(null);
  const [episodeForImageEdit, setEpisodeForImageEdit] = useState<MediaItem | null>(null);
  const [isMediaInfoOpen, setIsMediaInfoOpen] = useState(false);
  const [isRefreshingMetadata, setIsRefreshingMetadata] = useState(false);
  const [refreshToast, setRefreshToast] = useState<string | null>(null);
  const [isOptionsMenuOpen, setIsOptionsMenuOpen] = useState(false);
  const optionsMenuRef = useRef<HTMLDivElement>(null);
  const tracksRef = useRef<HTMLDivElement>(null);
  const episodesSectionRef = useRef<HTMLDivElement>(null);

  const scrollToTracks = () => {
    tracksRef.current?.scrollIntoView({ behavior: 'smooth' });
  };

  const handleRefreshMetadata = async () => {
    if (!session || isRefreshingMetadata) return;
    setIsRefreshingMetadata(true);
    setIsOptionsMenuOpen(false);
    setRefreshToast('Refreshing metadata from providers...');

    try {
      const ok = await refreshItemMetadata(session, detailedItem.id);
      if (ok) {
        setRefreshToast('Metadata refreshed');
        setTimeout(async () => {
          try {
            const fresh = await fetchItemDetails(session, detailedItem.id);
            setDetailedItem(fresh);
          } catch {}
        }, 1500);
      } else {
        setRefreshToast('Failed to refresh metadata');
      }
    } catch (e) {
      setRefreshToast('Error refreshing metadata');
    } finally {
      setIsRefreshingMetadata(false);
      setTimeout(() => setRefreshToast(null), 3000);
    }
  };

  // Close options menu on click outside
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (optionsMenuRef.current && !optionsMenuRef.current.contains(e.target as Node)) {
        setIsOptionsMenuOpen(false);
      }
    };
    if (isOptionsMenuOpen) {
      document.addEventListener('mousedown', handleClickOutside);
      return () => document.removeEventListener('mousedown', handleClickOutside);
    }
  }, [isOptionsMenuOpen]);

  // Handle ESC key to go back
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onBack();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [onBack]);

  const handleImageUpdated = async () => {
    if (!session) return;
    try {
      const refreshed = await fetchItemDetails(session, detailedItem.id);
      setDetailedItem(refreshed);
      setLogoFailed(false);
    } catch (e) {
      console.warn('Failed to refresh details after image update:', e);
    }
  };

  const isSeries =
    detailedItem.mediaType === 'Series' ||
    (!detailedItem.mediaType && detailedItem.seriesTitle);

  useEffect(() => {
    setLogoFailed(false);
  }, [detailedItem.id]);

  // Keep sessionStorage in sync whenever detailedItem updates with fresh server data
  useEffect(() => {
    if (detailedItem && detailedItem.id) {
      try {
        sessionStorage.setItem('crustyfin_active_details_item', JSON.stringify(detailedItem));
        sessionStorage.setItem('crustyfin_active_details_id', detailedItem.id);
      } catch {}
    }
  }, [detailedItem]);

  // Fetch full item details
  useEffect(() => {
    let isMounted = true;
    if (session) {
      setIsLoadingDetails(true);
      fetchItemDetails(session, media.id)
        .then((fullItem) => {
          if (!isMounted) return;
          setDetailedItem(fullItem);
          setIsLoadingDetails(false);

          // Select default media source if available
          if (fullItem.mediaSources && fullItem.mediaSources.length > 0) {
            setSelectedSourceId(fullItem.mediaSources[0].id);
          }
        })
        .catch((err) => {
          console.warn('Could not fetch full item details:', err);
          if (isMounted) setIsLoadingDetails(false);
        });
    } else {
      setIsLoadingDetails(false);
    }
    return () => {
      isMounted = false;
    };
  }, [session, media.id]);

  // Load Seasons if it's a TV series
  useEffect(() => {
    let isMounted = true;
    if (session && isSeries) {
      fetchShowSeasons(session, media.id).then((seasonsList) => {
        if (!isMounted) return;
        setSeasons(seasonsList);
        if (seasonsList.length > 0) {
          setSelectedSeasonId(seasonsList[0].id);
        }
      });
    }
    return () => {
      isMounted = false;
    };
  }, [session, isSeries, media.id]);

  // Load episodes when selectedSeasonId changes
  useEffect(() => {
    let isMounted = true;
    if (session && isSeries && selectedSeasonId) {
      setIsLoadingEpisodes(true);
      fetchSeasonEpisodes(session, media.id, selectedSeasonId).then((eps) => {
        if (!isMounted) return;
        setEpisodes(eps);
        setIsLoadingEpisodes(false);
      });
    }
    return () => {
      isMounted = false;
    };
  }, [session, isSeries, media.id, selectedSeasonId]);

  // Dynamic resolution calculation from loaded episodes for TV Series
  const effectiveResolution = useMemo(() => {
    if (isSeries && episodes.length > 0) {
      if (episodes.some((e) => e.resolution === '4K HDR')) return '4K HDR';
      if (episodes.some((e) => e.resolution === '4K')) return '4K';
      if (episodes.some((e) => e.resolution === '1440p HDR')) return '1440p HDR';
      if (episodes.some((e) => e.resolution === '1440p')) return '1440p';
      if (episodes.some((e) => e.resolution === '1080p HDR')) return '1080p HDR';
      if (episodes.some((e) => e.resolution === '1080p')) return '1080p';
      if (episodes.some((e) => e.resolution === '720p')) return '720p';
      if (episodes[0]?.resolution) return episodes[0].resolution;
    }
    return detailedItem.resolution;
  }, [isSeries, episodes, detailedItem.resolution]);

  useEffect(() => {
    if (isSeries && episodes.length > 0) {
      let bestRes = '';
      if (episodes.some((e) => e.resolution === '4K HDR')) bestRes = '4K HDR';
      else if (episodes.some((e) => e.resolution === '4K')) bestRes = '4K';
      else if (episodes.some((e) => e.resolution === '1440p HDR')) bestRes = '1440p HDR';
      else if (episodes.some((e) => e.resolution === '1440p')) bestRes = '1440p';
      else if (episodes.some((e) => e.resolution === '1080p HDR')) bestRes = '1080p HDR';
      else if (episodes.some((e) => e.resolution === '1080p')) bestRes = '1080p';
      else if (episodes.some((e) => e.resolution === '720p')) bestRes = '720p';
      else if (episodes[0]?.resolution) bestRes = episodes[0].resolution;

      const firstEpWithStreams = episodes.find((e) => e.mediaStreams && e.mediaStreams.length > 0) || episodes[0];

      setDetailedItem((prev) => {
        let changed = false;
        const next = { ...prev };
        if (bestRes && bestRes !== prev.resolution) {
          next.resolution = bestRes as any;
          changed = true;
        }
        if (firstEpWithStreams?.audioCodec && prev.audioCodec === 'AAC Stereo') {
          next.audioCodec = firstEpWithStreams.audioCodec;
          changed = true;
        }
        if ((!prev.mediaStreams || prev.mediaStreams.length === 0) && firstEpWithStreams?.mediaStreams) {
          next.mediaStreams = firstEpWithStreams.mediaStreams;
          changed = true;
        }
        if ((!prev.mediaSources || prev.mediaSources.length === 0) && firstEpWithStreams?.mediaSources) {
          next.mediaSources = firstEpWithStreams.mediaSources;
          changed = true;
        }
        return changed ? next : prev;
      });
    }
  }, [isSeries, episodes]);

  // Determine active media source
  const activeSource: MediaSourceItem | undefined = useMemo(() => {
    if (!detailedItem.mediaSources || detailedItem.mediaSources.length === 0) {
      return undefined;
    }
    if (selectedSourceId) {
      return (
        detailedItem.mediaSources.find((s) => s.id === selectedSourceId) ||
        detailedItem.mediaSources[0]
      );
    }
    return detailedItem.mediaSources[0];
  }, [detailedItem.mediaSources, selectedSourceId]);

  // Active streams based on selected source (or item streams)
  const availableStreams = useMemo(() => {
    if (activeSource && activeSource.mediaStreams && activeSource.mediaStreams.length > 0) {
      return activeSource.mediaStreams;
    }
    return detailedItem.mediaStreams || [];
  }, [activeSource, detailedItem.mediaStreams]);

  const audioStreams = useMemo(
    () => availableStreams.filter((s) => s.type === 'Audio'),
    [availableStreams]
  );

  const subtitleStreams = useMemo(
    () => availableStreams.filter((s) => s.type === 'Subtitle'),
    [availableStreams]
  );

  // Set default audio track based on global preferences and intelligent native track detection
  useEffect(() => {
    if (audioStreams.length > 0) {
      const isCurrentValid = audioStreams.some((s) => s.index === selectedAudioIndex);
      if (!isCurrentValid) {
        const prefs = getUserMediaPreferences();
        const best = selectPreferredAudioTrack(detailedItem, audioStreams, prefs.preferredAudioLanguage);
        if (best) {
          setSelectedAudioIndex(best.index);
        }
      }
    }
  }, [audioStreams, selectedAudioIndex, detailedItem]);

  // Set default subtitle track based on global preferences
  useEffect(() => {
    if (subtitleStreams.length > 0 && selectedSubIndex === undefined) {
      const prefs = getUserMediaPreferences();
      if (prefs.defaultSubtitleMode === 'off') {
        setSelectedSubIndex(-1); // off
      } else if (prefs.defaultSubtitleMode === 'forced') {
        const forced = subtitleStreams.find((s) => s.isForced);
        setSelectedSubIndex(forced ? forced.index : -1);
      } else {
        const langMatch = subtitleStreams.find(
          (s) => s.language?.toLowerCase() === prefs.preferredSubtitleLanguage.toLowerCase()
        );
        if (langMatch) {
          setSelectedSubIndex(langMatch.index);
        } else {
          const def = subtitleStreams.find((s) => s.isDefault);
          setSelectedSubIndex(def ? def.index : -1);
        }
      }
    }
  }, [subtitleStreams, selectedSubIndex]);

  // Handle Play Action
  const handlePlayCurrent = (targetItem = detailedItem) => {
    onPlay(targetItem, {
      sourceId: selectedSourceId || undefined,
      audioIndex: selectedAudioIndex,
      subtitleIndex: selectedSubIndex,
    });
  };

  // Toggle Watched status for the current item
  const handleToggleWatchedCurrent = () => {
    const nextPlayed = !detailedItem.isPlayed;
    setDetailedItem((prev) => ({ ...prev, isPlayed: nextPlayed }));
    onToggleWatched(detailedItem, nextPlayed);
  };

  // Toggle Watched status for an episode
  const handleToggleEpisodeWatched = (ep: MediaItem, e: React.MouseEvent) => {
    e.stopPropagation();
    const nextPlayed = !ep.isPlayed;
    setEpisodes((prev) =>
      prev.map((item) => (item.id === ep.id ? { ...item, isPlayed: nextPlayed } : item))
    );
    onToggleWatched(ep, nextPlayed);
  };

  // Toggle Watched for the entire season
  const handleToggleSeasonWatched = () => {
    const currentSeason = seasons.find((s) => s.id === selectedSeasonId);
    if (!currentSeason) return;
    const nextPlayed = !currentSeason.isPlayed;
    setSeasons((prev) =>
      prev.map((s) => (s.id === selectedSeasonId ? { ...s, isPlayed: nextPlayed } : s))
    );
    // Mark all episodes in this season
    setEpisodes((prev) => prev.map((e) => ({ ...e, isPlayed: nextPlayed })));
    onToggleWatched(
      {
        ...detailedItem,
        id: currentSeason.id,
        mediaType: 'Season',
        title: `${detailedItem.title} - ${currentSeason.name}`,
      },
      nextPlayed
    );
  };

  return (
    <div className="w-full min-h-[85vh] select-none text-white animate-in fade-in duration-200 pb-16">
      {/* Cinematic Full-Bleed Hero Section matching Reference */}
      <div
        onContextMenu={(e) => openContextMenu(detailedItem, e)}
        className="relative w-full overflow-hidden min-h-[68vh] sm:min-h-[74vh] lg:min-h-[78vh] flex flex-col justify-end items-center text-center pb-12 sm:pb-16 pt-24 mb-6"
      >
        {/* Full-Bleed Expansive Backdrop */}
        <div className="absolute inset-0 overflow-hidden pointer-events-none z-0">
          <img
            src={detailedItem.backdropUrl}
            alt={detailedItem.title}
            className="w-full h-full object-cover object-[center_20%] opacity-90 scale-100"
          />
          {/* Subtle top gradient ensuring navbar readability */}
          <div className="absolute inset-x-0 top-0 h-44 bg-gradient-to-b from-[#0D0D0F]/90 via-[#0D0D0F]/40 to-transparent pointer-events-none" />
          {/* Soft vignette on edges */}
          <div className="absolute inset-y-0 left-0 w-36 bg-gradient-to-r from-[#0D0D0F]/70 to-transparent pointer-events-none" />
          <div className="absolute inset-y-0 right-0 w-36 bg-gradient-to-l from-[#0D0D0F]/70 to-transparent pointer-events-none" />
          {/* Smooth bottom cinematic fade into page background */}
          <div className="absolute inset-x-0 bottom-0 h-72 sm:h-96 bg-gradient-to-t from-[#0D0D0F] via-[#0D0D0F]/80 via-40% to-transparent pointer-events-none" />
        </div>

        {/* Centered Hero Content */}
        <div className="relative z-20 pointer-events-auto flex flex-col items-center max-w-4xl px-4 sm:px-6">
          {/* Title Logo (Fallback to Modern Condensed Bold Typography) */}
          {detailedItem.logoUrl && !logoFailed ? (
            <div className="mb-4 max-w-[340px] sm:max-w-[480px] md:max-w-[560px] lg:max-w-[640px] flex justify-center">
              <img
                src={detailedItem.logoUrl}
                alt={detailedItem.title}
                className="max-h-24 sm:max-h-32 md:max-h-40 w-auto object-contain drop-shadow-[0_12px_28px_rgba(0,0,0,0.95)]"
                onError={() => setLogoFailed(true)}
              />
            </div>
          ) : (
            <h1 className="text-4xl sm:text-6xl md:text-7xl lg:text-8xl font-black uppercase tracking-tight text-white drop-shadow-[0_12px_28px_rgba(0,0,0,0.95)] mb-3 leading-none">
              {detailedItem.title}
            </h1>
          )}

          {/* Centered Metadata Line */}
          <div className="flex flex-wrap items-center justify-center gap-x-3.5 gap-y-1.5 text-xs sm:text-sm font-medium text-zinc-300 drop-shadow mb-6">
            {detailedItem.year && <span>{detailedItem.year}</span>}

            {detailedItem.durationMinutes > 0 && (
              <span>
                {Math.floor(detailedItem.durationMinutes / 60) > 0
                  ? `${Math.floor(detailedItem.durationMinutes / 60)}h ${detailedItem.durationMinutes % 60}m`
                  : `${detailedItem.durationMinutes}m`}
              </span>
            )}

            {detailedItem.rating && (
              <span className="px-1.5 py-0.5 rounded text-[11px] font-bold border border-white/30 text-zinc-200">
                {detailedItem.rating}
              </span>
            )}

            {detailedItem.communityRating && (
              <span className="flex items-center gap-1 font-bold text-amber-400">
                <Star className="w-3.5 h-3.5 fill-current" />
                {detailedItem.communityRating.toFixed(1)}
              </span>
            )}

            {effectiveResolution && (
              <span className="px-1.5 py-0.5 rounded text-[10px] font-mono font-bold bg-white/10 text-zinc-300 border border-white/15">
                {effectiveResolution}
              </span>
            )}

            {detailedItem.durationMinutes > 0 && formatEndsAt(detailedItem.durationMinutes) && (
              <span className="text-zinc-400">
                {formatEndsAt(detailedItem.durationMinutes)}
              </span>
            )}
          </div>

          {/* Centered Action Bar (Play button + Circular Icon controls) */}
          <div className="flex items-center justify-center gap-3">
            {/* Play Button */}
            <button
              onClick={() => handlePlayCurrent()}
              className="px-8 py-3 rounded-full font-bold text-sm tracking-wide flex items-center gap-2.5 bg-white text-black hover:bg-zinc-200 transition-all duration-150 active:scale-95 shadow-xl shadow-white/10 hover:shadow-white/20"
            >
              <Play className="w-4 h-4 fill-current translate-x-0.5" />
              <span>Play</span>
            </button>

            {/* Quick Tracks / Versions Jump */}
            <button
              onClick={scrollToTracks}
              className="w-11 h-11 rounded-full flex items-center justify-center bg-white/10 hover:bg-white/20 border border-white/15 text-white transition-all active:scale-95 backdrop-blur-md shadow-lg"
              title="Audio & Subtitle Tracks / Versions"
            >
              <FileVideo className="w-5 h-5" />
            </button>

            {/* Direct Tick Mark: Mark Watched */}
            <button
              onClick={handleToggleWatchedCurrent}
              className={`w-11 h-11 rounded-full flex items-center justify-center border transition-all active:scale-95 backdrop-blur-md shadow-lg ${
                detailedItem.isPlayed
                  ? 'bg-emerald-500/20 border-emerald-500 text-emerald-400 hover:bg-emerald-500/30'
                  : 'bg-white/10 border-white/15 text-white hover:bg-white/20'
              }`}
              title={detailedItem.isPlayed ? 'Marked as Watched' : 'Mark as Watched'}
            >
              <Check className={`w-5 h-5 ${detailedItem.isPlayed ? 'stroke-[3]' : 'stroke-[2]'}`} />
            </button>

            {/* Heart Toggle: Favorite */}
            {onToggleFavorite && (
              <button
                onClick={() => {
                  const nextFav = !detailedItem.isFavorite;
                  setDetailedItem((prev) => ({ ...prev, isFavorite: nextFav }));
                  onToggleFavorite(detailedItem, nextFav);
                }}
                className={`w-11 h-11 rounded-full flex items-center justify-center border transition-all active:scale-95 backdrop-blur-md shadow-lg ${
                  detailedItem.isFavorite
                    ? 'bg-rose-500/20 border-rose-500 text-rose-400 hover:bg-rose-500/30'
                    : 'bg-white/10 border-white/15 text-white hover:bg-white/20'
                }`}
                title={detailedItem.isFavorite ? 'Remove from Favorites' : 'Add to Favorites'}
              >
                <Heart
                  className={`w-5 h-5 ${
                    detailedItem.isFavorite ? 'fill-current text-rose-400' : 'text-white'
                  }`}
                />
              </button>
            )}

            {/* Direct Edit Images Button */}
            {session && (
              <button
                onClick={() => setIsEditImagesOpen(true)}
                className="w-11 h-11 rounded-full flex items-center justify-center bg-white/10 hover:bg-white/20 border border-white/15 text-white transition-all active:scale-95 backdrop-blur-md shadow-lg"
                title="Edit Images (Scrape Posters, Backdrops, Logos)"
              >
                <ImageIcon className="w-5 h-5" />
              </button>
            )}

            {/* Direct Media Info Button */}
            <button
              onClick={() => setIsMediaInfoOpen(true)}
              className="w-11 h-11 rounded-full flex items-center justify-center bg-white/10 hover:bg-white/20 border border-white/15 text-white transition-all active:scale-95 backdrop-blur-md shadow-lg"
              title="Media Info (File Container, Bitrate, Audio & Subtitle Specs)"
            >
              <Info className="w-5 h-5" />
            </button>

            {/* Direct Refresh Metadata Button */}
            {session && (
              <button
                onClick={handleRefreshMetadata}
                disabled={isRefreshingMetadata}
                className="w-11 h-11 rounded-full flex items-center justify-center bg-white/10 hover:bg-white/20 border border-white/15 text-white transition-all active:scale-95 backdrop-blur-md shadow-lg disabled:opacity-50"
                title="Refresh Metadata (TMDB / FanArt / TVDB)"
              >
                <RotateCw className={`w-5 h-5 ${isRefreshingMetadata ? 'animate-spin text-emerald-400' : ''}`} />
              </button>
            )}

            {/* More Options 3-Dots Button with Jellyfin Menu matching Screenshot 1 */}
            {session && (
              <div className="relative" ref={optionsMenuRef}>
                <button
                  onClick={() => setIsOptionsMenuOpen((prev) => !prev)}
                  className={`w-11 h-11 rounded-full flex items-center justify-center border transition-all active:scale-95 backdrop-blur-md shadow-lg ${
                    isOptionsMenuOpen
                      ? 'bg-white text-black border-white'
                      : 'bg-white/10 border-white/15 text-white hover:bg-white/20'
                  }`}
                  title="More Options"
                >
                  <MoreVertical className="w-5 h-5" />
                </button>

                {isOptionsMenuOpen && (
                  <div className="absolute right-0 bottom-full mb-3 w-52 rounded-2xl bg-[#16161C]/95 border border-white/15 shadow-2xl backdrop-blur-xl p-1.5 flex flex-col gap-1 z-50 text-left animate-in fade-in zoom-in-95 duration-150">
                    <button
                      onClick={() => {
                        setIsOptionsMenuOpen(false);
                        setIsEditImagesOpen(true);
                      }}
                      className="px-3 py-2.5 rounded-xl text-xs font-bold text-zinc-200 hover:text-white hover:bg-white/10 flex items-center gap-2.5 transition-colors"
                    >
                      <ImageIcon className="w-4 h-4 text-white" />
                      <span>Edit images</span>
                    </button>

                    <button
                      onClick={() => {
                        setIsOptionsMenuOpen(false);
                        setIsMediaInfoOpen(true);
                      }}
                      className="px-3 py-2.5 rounded-xl text-xs font-bold text-zinc-200 hover:text-white hover:bg-white/10 flex items-center gap-2.5 transition-colors"
                    >
                      <Info className="w-4 h-4 text-zinc-400" />
                      <span>Media Info</span>
                    </button>

                    <button
                      onClick={handleRefreshMetadata}
                      className="px-3 py-2.5 rounded-xl text-xs font-bold text-zinc-200 hover:text-white hover:bg-white/10 flex items-center gap-2.5 transition-colors"
                    >
                      <RotateCw className="w-4 h-4 text-zinc-400" />
                      <span>Refresh metadata</span>
                    </button>

                    <button
                      onClick={() => {
                        setIsOptionsMenuOpen(false);
                        if (detailedItem.streamUrl) {
                          // Strip token from clipboard URL to prevent credential leakage
                          const sanitized = detailedItem.streamUrl
                            .replace(/([?&])api_key=[^&]+(&|$)/, '$1')
                            .replace(/[?&]$/, '');
                          navigator.clipboard.writeText(sanitized);
                        }
                      }}
                      className="px-3 py-2.5 rounded-xl text-xs font-bold text-zinc-200 hover:text-white hover:bg-white/10 flex items-center gap-2.5 transition-colors"
                    >
                      <Copy className="w-4 h-4 text-zinc-400" />
                      <span>Copy Stream URL</span>
                    </button>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Lower Content Section (Below the Hero Fade) */}
      <div className="relative z-20 max-w-7xl mx-auto px-6 lg:px-12 flex flex-col gap-10">
        {/* Tagline & Overview & Genres */}
        <div className="flex flex-col gap-3 text-left">
          {detailedItem.tagline && (
            <p className="text-base sm:text-lg italic font-medium text-zinc-300">
              "{detailedItem.tagline}"
            </p>
          )}

          {detailedItem.overview && (
            <p className="text-sm sm:text-base text-zinc-300/90 leading-relaxed font-normal">
              {detailedItem.overview}
            </p>
          )}

          {detailedItem.genres && detailedItem.genres.length > 0 && (
            <div className="flex items-center gap-2 flex-wrap pt-1">
              {detailedItem.genres.map((g) => (
                <span
                  key={g}
                  className="px-3 py-1 rounded-full text-xs font-semibold bg-white/5 border border-white/10 text-zinc-300"
                >
                  {g}
                </span>
              ))}
            </div>
          )}
        </div>

        {/* Media Versions, Audio Track, Subtitle Selectors Strip */}
        <div
          ref={tracksRef}
          className="rounded-[22px] bg-[#141416]/85 border border-white/10 p-6 sm:p-8 flex flex-col gap-6 shadow-2xl backdrop-blur-xl"
        >
          {/* Multiple Versions / Video Files Selector (e.g. The Odyssey 4K Remux vs 4K Compressed) */}
          {detailedItem.mediaSources && detailedItem.mediaSources.length > 1 && (
            <div className="flex flex-col gap-2">
              <div className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-zinc-300">
                <FileVideo className="w-3.5 h-3.5 text-white" />
                <span>VIDEO VERSION / FILE SELECTION</span>
                <span className="text-[10px] font-mono text-zinc-500 font-normal">
                  (e.g. Remux vs Compressed)
                </span>
              </div>
              <div className="flex items-center gap-2 flex-wrap">
                {detailedItem.mediaSources.map((source) => {
                  const isSelected = activeSource?.id === source.id;
                  return (
                    <button
                      key={source.id}
                      onClick={() => {
                        setSelectedSourceId(source.id);
                        setSelectedAudioIndex(undefined);
                        setSelectedSubIndex(undefined);
                      }}
                      className={`px-4 py-2 rounded-xl text-xs font-bold flex items-center gap-2.5 transition-all border ${
                        isSelected
                          ? 'bg-white text-black border-white shadow-md'
                          : 'bg-[#17171A] border-white/10 text-zinc-300 hover:border-white/30 hover:text-white'
                      }`}
                    >
                      <HardDrive className="w-3.5 h-3.5" />
                      <span>{source.name}</span>
                      {source.container && (
                        <span
                          className={`text-[9px] uppercase px-1.5 py-0.5 rounded font-mono ${
                            isSelected ? 'bg-black/15 text-black' : 'bg-white/10 text-zinc-300'
                          }`}
                        >
                          {source.container}
                        </span>
                      )}
                      {source.size ? (
                        <span
                          className={`text-[10px] font-mono ${
                            isSelected ? 'text-zinc-800' : 'text-zinc-400'
                          }`}
                        >
                          {formatBytes(source.size)}
                        </span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* Audio Track & Subtitle Track Selectors */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-5 pt-1">
            {/* Audio Track Selector */}
            {audioStreams.length > 0 && (
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-zinc-300">
                  <Volume2 className="w-3.5 h-3.5 text-white" />
                  <span>PREFERRED AUDIO TRACK</span>
                  <span className="text-[10px] font-mono text-zinc-500">
                    ({audioStreams.length} available)
                  </span>
                </div>
                <div className="flex flex-col gap-1.5">
                  {audioStreams.map((ast) => {
                    const isSelected = selectedAudioIndex === ast.index;
                    const nativeCodes = detectNativeLanguageCodes(detailedItem);
                    const lang = (ast.language || '').toLowerCase().trim();
                    const title = ((ast.displayTitle || '') + ' ' + (ast.title || '')).toLowerCase();
                    const isNative = nativeCodes.includes(lang) || /\b(original|orig|оригинал|native|чистый)\b/i.test(title);
                    const isTrackerDub = (['rus', 'ru'].includes(lang) && !nativeCodes.includes('rus')) ||
                      /\b(dub|дубляж|дублирован|mvo|dvo|avo|мво|дво|аво|закадр|многоголос)\b/i.test(title);

                    return (
                      <button
                        key={ast.index}
                        onClick={() => setSelectedAudioIndex(ast.index)}
                        className={`px-3 py-2 rounded-lg text-xs font-mono text-left flex items-center justify-between border transition-all ${
                          isSelected
                            ? 'bg-white/10 border-white text-white font-bold shadow-sm'
                            : 'bg-[#17171A] border-white/5 text-zinc-400 hover:text-zinc-200 hover:border-white/20'
                        }`}
                      >
                        <div className="flex items-center gap-2 truncate">
                          <span
                            className={`w-2 h-2 rounded-full ${
                              isSelected ? 'bg-white' : 'bg-transparent'
                            }`}
                          />
                          <span className="truncate">
                            {ast.displayTitle ||
                              `${ast.language?.toUpperCase() || 'Audio'} • ${ast.codec}`}
                          </span>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0 ml-2">
                          {isNative && (
                            <span className="text-[9px] font-bold uppercase tracking-wider px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-400 border border-emerald-500/30">
                              Native
                            </span>
                          )}
                          {!isNative && isTrackerDub && (
                            <span className="text-[9px] uppercase px-1.5 py-0.5 rounded bg-zinc-800 text-zinc-400 border border-white/5">
                              Dub
                            </span>
                          )}
                          {ast.channels && (
                            <span className="text-[10px] px-1.5 py-0.5 rounded bg-black/40 text-zinc-400">
                              {ast.channels === 6 ? '5.1' : ast.channels === 8 ? '7.1' : 'Stereo'}
                            </span>
                          )}
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {/* Subtitle Track Selector */}
            <div className="flex flex-col gap-2">
              <div className="flex items-center gap-2 text-xs font-bold uppercase tracking-wider text-zinc-300">
                <Subtitles className="w-3.5 h-3.5 text-white" />
                <span>PREFERRED SUBTITLES</span>
                <span className="text-[10px] font-mono text-zinc-500">
                  ({subtitleStreams.length} available)
                </span>
              </div>
              <div className="flex flex-col gap-1.5 max-h-48 overflow-y-auto no-scrollbar">
                {/* None / Off Option */}
                <button
                  onClick={() => setSelectedSubIndex(-1)}
                  className={`px-3 py-2 rounded-lg text-xs font-mono text-left flex items-center gap-2 border transition-all ${
                    selectedSubIndex === -1
                      ? 'bg-white/10 border-white text-white font-bold shadow-sm'
                      : 'bg-[#17171A] border-white/5 text-zinc-400 hover:text-zinc-200 hover:border-white/20'
                  }`}
                >
                  <span
                    className={`w-2 h-2 rounded-full ${
                      selectedSubIndex === -1 ? 'bg-white' : 'bg-transparent'
                    }`}
                  />
                  <span>Off / No Subtitles</span>
                </button>

                {/* Available Subtitle Tracks */}
                {subtitleStreams.map((sub) => {
                  const isSelected = selectedSubIndex === sub.index;
                  return (
                    <button
                      key={sub.index}
                      onClick={() => setSelectedSubIndex(sub.index)}
                      className={`px-3 py-2 rounded-lg text-xs font-mono text-left flex items-center justify-between border transition-all ${
                        isSelected
                          ? 'bg-white/10 border-white text-white font-bold shadow-sm'
                          : 'bg-[#17171A] border-white/5 text-zinc-400 hover:text-zinc-200 hover:border-white/20'
                      }`}
                    >
                      <div className="flex items-center gap-2 truncate">
                        <span
                          className={`w-2 h-2 rounded-full ${
                            isSelected ? 'bg-white' : 'bg-transparent'
                          }`}
                        />
                        <span className="truncate">
                          {sub.displayTitle ||
                            `${sub.language?.toUpperCase() || 'Sub'} • ${sub.codec}`}
                        </span>
                      </div>
                      {sub.isForced && (
                        <span className="text-[9px] uppercase px-1 py-0.5 rounded bg-amber-500/20 text-amber-300 shrink-0 ml-2">
                          Forced
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        </div>

        {/* TV SHOW SEASONS & EPISODES BROWSER */}
        {isSeries && (
          <div className="flex flex-col gap-8">
            {/* SEASONS AS SEPARATE CARDS (Jellyfin Desktop App style) */}
            <div className="flex flex-col gap-4">
              <div className="flex items-center justify-between pb-3 border-b border-white/10">
                <div className="flex items-center gap-3">
                  <Layers className="w-5 h-5 text-white" />
                  <h2 className="text-xl font-black uppercase tracking-wider text-white">
                    SEASONS
                  </h2>
                  <span className="text-xs font-mono text-zinc-400 font-normal">
                    ({seasons.length} {seasons.length === 1 ? 'season' : 'seasons'})
                  </span>
                </div>
              </div>

              {/* Season Cards Grid */}
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-4 py-3 px-1">
                {seasons.map((season) => {
                  const isSelected = selectedSeasonId === season.id;
                  return (
                    <div
                      key={season.id}
                      onClick={() => {
                        setSelectedSeasonId(season.id);
                        episodesSectionRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
                      }}
                      onContextMenu={(e) => openContextMenu(season, e)}
                      className="cursor-pointer group flex flex-col relative z-0 hover:z-10"
                    >
                      {/* Season Poster Card Frame (2:3 Aspect Ratio) */}
                      <div
                        className={`relative aspect-[2/3] w-full rounded-[18px] overflow-hidden bg-zinc-900 border transition-all duration-200 group-hover:shadow-2xl ${
                          isSelected
                            ? 'ring-2 ring-inset ring-white border-white shadow-xl shadow-white/15'
                            : 'border-white/10 group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80 group-hover:border-white/80'
                        }`}
                      >
                        <img
                          src={season.posterUrl || detailedItem.posterUrl}
                        alt={season.name}
                        className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                        onError={(e) => {
                          (e.target as HTMLImageElement).src = detailedItem.posterUrl;
                        }}
                      />

                      {/* Active Indicator Tag */}
                      {isSelected && (
                        <div className="absolute top-2.5 left-2.5 z-20">
                          <span className="px-2 py-0.5 rounded-full text-[9px] font-black tracking-wider uppercase bg-white text-black shadow-md">
                            Selected
                          </span>
                        </div>
                      )}

                      {/* Top Action buttons: Edit Images & Watched Toggle */}
                      <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 z-20">
                        {/* Edit images button for this season */}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            setSeasonForImageEdit(season);
                          }}
                          className="w-7 h-7 rounded-full bg-black/60 border border-white/20 text-white/70 hover:text-white hover:border-white hover:bg-black/90 flex items-center justify-center transition-all shadow-md"
                          title={`Edit images for ${season.name}`}
                          aria-label={`Edit images for ${season.name}`}
                        >
                          <ImageIcon className="w-3.5 h-3.5" />
                        </button>

                        {/* Watched toggle for season */}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            handleToggleSeasonWatched();
                          }}
                          className={`w-7 h-7 rounded-full flex items-center justify-center transition-all shadow-md ${
                            season.isPlayed
                              ? 'bg-emerald-500 text-black'
                              : 'bg-black/60 border border-white/20 text-white/50 hover:text-white hover:border-white'
                          }`}
                          title={season.isPlayed ? 'Season Watched' : 'Mark Season Watched'}
                        >
                          <Check className="w-3.5 h-3.5 stroke-[3]" />
                        </button>
                      </div>

                      {/* Bottom Vignette with Episode Count */}
                      <div className="absolute inset-x-0 bottom-0 p-3 bg-gradient-to-t from-black/90 via-black/40 to-transparent flex flex-col justify-end pointer-events-none">
                        <span className="text-[11px] font-mono font-medium text-zinc-300">
                          {season.episodeCount ? `${season.episodeCount} eps` : ''}
                        </span>
                      </div>
                    </div>

                    {/* Season Title and Subtitle underneath */}
                    <div className="mt-2.5 px-1">
                      <div
                        className={`text-sm font-bold tracking-tight truncate transition-colors ${
                          isSelected ? 'text-white' : 'text-zinc-200 group-hover:text-white'
                        }`}
                      >
                        {season.name}
                      </div>
                      <div className="text-xs text-zinc-400 mt-0.5 truncate">
                        {season.episodeCount ? `${season.episodeCount} Episodes` : 'Episodes'}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* EPISODES AS CARDS (for the selected season) */}
          <div ref={episodesSectionRef} className="flex flex-col gap-5 pt-2">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3 pb-3 border-b border-white/10">
              <div className="flex items-center gap-3">
                <Tv className="w-5 h-5 text-white" />
                <h3 className="text-lg font-bold text-white tracking-tight">
                  {(seasons.find((s) => s.id === selectedSeasonId) || seasons[0])?.name || 'Season'} Episodes
                </h3>
                <span className="text-xs font-mono text-zinc-400 font-normal">
                  ({episodes.length} {episodes.length === 1 ? 'episode' : 'episodes'})
                </span>
              </div>

              {/* Action buttons for current season */}
              <div className="flex items-center gap-2">
                {selectedSeasonId && (
                  <button
                    type="button"
                    onClick={() => {
                      const cur = seasons.find((s) => s.id === selectedSeasonId) || seasons[0];
                      if (cur) setSeasonForImageEdit(cur);
                    }}
                    className="px-3.5 py-1.5 rounded-full text-xs font-bold bg-[#17171A] border border-white/10 text-zinc-300 hover:text-white hover:border-white/30 flex items-center gap-2 transition-all shadow-sm"
                    title="Change images for this season"
                  >
                    <ImageIcon className="w-3.5 h-3.5 text-white" />
                    <span>Change Season Images</span>
                  </button>
                )}

                {selectedSeasonId && (
                  <button
                    type="button"
                    onClick={handleToggleSeasonWatched}
                    className="px-3.5 py-1.5 rounded-full text-xs font-bold bg-[#17171A] border border-white/10 text-zinc-300 hover:text-white hover:border-white/30 flex items-center gap-2 transition-all shadow-sm"
                    title="Toggle Season Watched Status"
                  >
                    <Check className="w-3.5 h-3.5" />
                    <span>Mark Season Watched</span>
                  </button>
                )}
              </div>
            </div>

            {/* Episode Cards Grid */}
            {isLoadingEpisodes ? (
              <div className="py-16 flex items-center justify-center gap-3 text-xs font-mono text-zinc-500">
                <Loader2 className="w-4 h-4 animate-spin text-white" />
                <span>Loading episodes...</span>
              </div>
            ) : episodes.length === 0 ? (
              <div className="py-12 text-center text-xs font-mono text-zinc-500">
                No episodes found for this season.
              </div>
            ) : (
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4 py-3 px-1">
                {episodes.map((ep) => {
                  return (
                    <div
                      key={ep.id}
                      onClick={() => handlePlayCurrent(ep)}
                      onContextMenu={(e) => openContextMenu(ep, e)}
                      className="flex flex-col gap-2.5 cursor-pointer group relative z-0 hover:z-10"
                    >
                      {/* Direct-Fit Episode Thumbnail Card */}
                      <div className="relative aspect-video w-full rounded-[18px] overflow-hidden bg-zinc-900 shadow-lg group-hover:ring-2 group-hover:ring-inset group-hover:ring-white/80 group-hover:shadow-2xl transition-all duration-200">
                        <img
                          src={ep.thumbUrl || ep.posterUrl || ep.backdropUrl || detailedItem.backdropUrl}
                          alt={ep.title}
                          className="w-full h-full object-cover group-hover:scale-108 transition-transform duration-300"
                          onError={(e) => {
                            (e.target as HTMLImageElement).src = detailedItem.backdropUrl;
                          }}
                        />

                        {/* Vignette Overlay */}
                        <div className="absolute inset-0 bg-gradient-to-t from-black/80 via-transparent to-black/20" />

                        {/* Play Overlay */}
                        <div className="absolute inset-0 bg-black/30 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
                          <div className="w-10 h-10 rounded-full bg-white text-black flex items-center justify-center shadow-lg transform group-hover:scale-105 transition-all">
                            <Play className="w-4 h-4 fill-current translate-x-0.5" />
                          </div>
                        </div>

                        {/* Episode Number Soft Pill Tag */}
                        <div className="absolute top-2.5 left-2.5">
                          <span className="px-2.5 py-0.5 rounded-full text-[10px] font-bold tracking-tight bg-[#EDE4D3] text-black shadow">
                            EP {ep.episodeNumber || 1}
                          </span>
                        </div>

                        {/* Episode Actions: Edit Image & Watched Tick Button */}
                        <div className="absolute top-2.5 right-2.5 flex items-center gap-1.5 z-20">
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              setEpisodeForImageEdit(ep);
                            }}
                            className="w-6 h-6 rounded-full bg-black/60 border border-white/20 text-white/60 hover:text-white hover:border-white flex items-center justify-center transition-all shadow"
                            title={`Change image for ${ep.title}`}
                          >
                            <ImageIcon className="w-3 h-3" />
                          </button>

                          <button
                            type="button"
                            onClick={(e) => handleToggleEpisodeWatched(ep, e)}
                            className={`w-6 h-6 rounded-full flex items-center justify-center transition-all ${
                              ep.isPlayed
                                ? 'bg-emerald-500 text-black shadow-md'
                                : 'bg-black/60 border border-white/20 text-white/50 hover:text-white hover:border-white'
                            }`}
                            title={ep.isPlayed ? 'Watched' : 'Mark Watched'}
                          >
                            <Check className="w-3.5 h-3.5 stroke-[3]" />
                          </button>
                        </div>

                        {/* Duration */}
                        {ep.durationMinutes > 0 && (
                          <div className="absolute bottom-2 right-2.5">
                            <span className="px-1.5 py-0.5 rounded text-[9px] font-mono font-medium bg-black/70 backdrop-blur-md text-zinc-300 border border-white/10">
                              {ep.durationMinutes}m
                            </span>
                          </div>
                        )}
                      </div>

                      {/* Title & Overview outside underneath */}
                      <div className="px-1">
                        <h4 className="text-xs font-bold text-white group-hover:text-zinc-200 truncate">
                          {ep.episodeNumber ? `E${ep.episodeNumber}: ` : ''}
                          {ep.title}
                        </h4>
                        <p className="text-[11px] text-zinc-400 line-clamp-2 mt-0.5 leading-relaxed">
                          {ep.overview || 'No description available.'}
                        </p>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}

      {/* Cast & Crew Section */}
      {detailedItem.people && detailedItem.people.length > 0 && (
        <div className="mt-10 flex flex-col gap-4">
          <div className="flex items-center justify-between">
            <h3 className="text-base sm:text-lg font-black uppercase tracking-wider text-white flex items-center gap-2">
              <span>Cast & Crew</span>
              <span className="text-xs font-mono font-normal text-zinc-500">
                ({detailedItem.people.length})
              </span>
            </h3>
          </div>
          <div className="flex items-stretch gap-4 overflow-x-auto px-4 py-3 -mx-4 no-scrollbar scroll-smooth">
            {detailedItem.people.map((person) => {
              const fallbackUrl = session?.serverUrl && person.name
                ? `${session.serverUrl}/Persons/${encodeURIComponent(person.name)}/Images/Primary?maxWidth=300${session.token ? `&api_key=${session.token}` : ''}`
                : undefined;
              const initialImg = person.imageUrl || fallbackUrl;

              return (
                <div
                  key={person.id}
                  className="w-40 sm:w-48 shrink-0 flex flex-col items-center text-center p-4 rounded-[22px] bg-[#141417] hover:bg-[#1C1C20] border border-white/10 hover:border-white/30 transition-all duration-200 group shadow-lg hover:shadow-2xl hover:scale-[1.03]"
                >
                  <div className="w-24 h-24 sm:w-28 sm:h-28 rounded-full overflow-hidden bg-zinc-800 mb-3.5 border-2 border-white/10 group-hover:border-white shadow-xl group-hover:scale-105 transition-all relative">
                    {initialImg ? (
                      <img
                        src={initialImg}
                        alt={person.name}
                        loading="lazy"
                        className="w-full h-full object-cover relative z-10"
                        onError={(e) => {
                          const target = e.target as HTMLImageElement;
                          if (fallbackUrl && target.src !== fallbackUrl) {
                            target.src = fallbackUrl;
                          } else {
                            target.style.display = 'none';
                          }
                        }}
                      />
                    ) : null}
                    <div className="absolute inset-0 z-0 flex items-center justify-center bg-gradient-to-tr from-zinc-800 to-zinc-700 text-base font-black text-white">
                      {person.name.slice(0, 2).toUpperCase()}
                    </div>
                  </div>
                <div className="text-xs sm:text-sm font-extrabold text-white group-hover:text-zinc-100 line-clamp-2 w-full leading-tight">
                  {person.name}
                </div>
                <div className="text-[11px] sm:text-xs text-zinc-400 font-medium line-clamp-2 mt-1 w-full leading-snug">
                  {person.role || person.type}
                </div>
                {person.type && person.type.toLowerCase() !== 'actor' && (
                  <span className="mt-2 px-2 py-0.5 rounded-full text-[9px] font-mono uppercase tracking-wider bg-white/10 text-zinc-300 border border-white/10">
                    {person.type}
                  </span>
                )}
              </div>
            );
          })}
        </div>
        </div>
      )}
      </div>

      {/* Edit Images Modal for Main Item (Show / Movie) */}
      {session && isEditImagesOpen && (
        <EditImagesModal
          media={detailedItem}
          session={session}
          isOpen={isEditImagesOpen}
          onClose={() => setIsEditImagesOpen(false)}
          onImageUpdated={handleImageUpdated}
        />
      )}

      {/* Edit Images Modal for Season */}
      {session && seasonForImageEdit && (
        <EditImagesModal
          media={{
            id: seasonForImageEdit.id,
            title: `${detailedItem.title} - ${seasonForImageEdit.name}`,
            year: detailedItem.year,
            mediaType: 'Season',
            posterUrl: seasonForImageEdit.posterUrl,
            backdropUrl: seasonForImageEdit.backdropUrl,
          }}
          session={session}
          isOpen={!!seasonForImageEdit}
          onClose={() => setSeasonForImageEdit(null)}
          onImageUpdated={() => {
            if (session) {
              fetchShowSeasons(session, media.id).then((fresh) => {
                setSeasons(fresh);
              });
            }
          }}
        />
      )}

      {/* Edit Images Modal for Episode */}
      {session && episodeForImageEdit && (
        <EditImagesModal
          media={{
            id: episodeForImageEdit.id,
            title: `${detailedItem.title} - ${episodeForImageEdit.episodeNumber ? `E${episodeForImageEdit.episodeNumber}: ` : ''}${episodeForImageEdit.title}`,
            year: detailedItem.year,
            mediaType: 'Episode',
            posterUrl: episodeForImageEdit.posterUrl,
            backdropUrl: episodeForImageEdit.backdropUrl,
          }}
          session={session}
          isOpen={!!episodeForImageEdit}
          onClose={() => setEpisodeForImageEdit(null)}
          onImageUpdated={() => {
            if (session && selectedSeasonId) {
              fetchSeasonEpisodes(session, media.id, selectedSeasonId).then((fresh) => {
                setEpisodes(fresh);
              });
            }
          }}
        />
      )}

      {/* Media Info Modal */}
      <MediaInfoModal
        media={detailedItem}
        isOpen={isMediaInfoOpen}
        onClose={() => setIsMediaInfoOpen(false)}
      />

      {/* Metadata Refresh Toast Notification */}
      {refreshToast && (
        <div className="fixed bottom-6 right-6 z-50 flex items-center gap-2.5 px-4 py-2.5 rounded-xl bg-[#17171A] border border-white/20 text-white font-mono text-xs shadow-2xl animate-in fade-in slide-in-from-bottom-2 duration-200">
          <RotateCw className={`w-3.5 h-3.5 ${isRefreshingMetadata ? 'animate-spin text-emerald-400' : 'text-emerald-400'}`} />
          <span>{refreshToast}</span>
        </div>
      )}
    </div>
  );
};

export default MediaDetailsPage;
