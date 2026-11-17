import React, { useState, useEffect, useCallback } from 'react';
import {
  X,
  ArrowLeft,
  Search,
  Plus,
  Trash2,
  CloudDownload,
  Loader2,
  Check,
  ChevronDown,
} from 'lucide-react';
import {
  MediaItem,
  ItemImageInfo,
  RemoteImageInfo,
} from '../types/media';
import {
  JellyfinSession,
  fetchItemImages,
  fetchRemoteImages,
  downloadRemoteImage,
  deleteItemImage,
} from '../services/jellyfinApi';

interface EditImagesModalProps {
  media: {
    id: string;
    title: string;
    year?: number;
    mediaType?: string;
    posterUrl?: string;
    backdropUrl?: string;
    [key: string]: any;
  };
  session: JellyfinSession;
  isOpen: boolean;
  onClose: () => void;
  onImageUpdated?: (updatedMediaId: string) => void;
}

const IMAGE_TYPES = [
  'Primary',
  'Backdrop',
  'Logo',
  'Thumb',
  'Banner',
  'Clearart',
  'Disc',
  'Box',
  'BoxRear',
  'Menu',
];

export const EditImagesModal: React.FC<EditImagesModalProps> = ({
  media,
  session,
  isOpen,
  onClose,
  onImageUpdated,
}) => {
  // Navigation view: 'overview' (current images) or 'search' (remote images scrape)
  const [view, setView] = useState<'overview' | 'search'>('overview');

  // Overview state
  const [currentImages, setCurrentImages] = useState<ItemImageInfo[]>([]);
  const [isLoadingImages, setIsLoadingImages] = useState<boolean>(true);
  const [deletingKey, setDeletingKey] = useState<string | null>(null);

  // Search state
  const [searchType, setSearchType] = useState<string>('Primary');
  const [selectedProvider, setSelectedProvider] = useState<string>('All');
  const [allLanguages, setAllLanguages] = useState<boolean>(true);
  const [remoteImages, setRemoteImages] = useState<RemoteImageInfo[]>([]);
  const [availableProviders, setAvailableProviders] = useState<string[]>([]);
  const [isLoadingRemote, setIsLoadingRemote] = useState<boolean>(false);
  const [downloadingUrl, setDownloadingUrl] = useState<string | null>(null);
  const [downloadSuccessUrl, setDownloadSuccessUrl] = useState<string | null>(null);

  // Custom URL input modal state
  const [customUrlType, setCustomUrlType] = useState<string | null>(null);
  const [customUrlInput, setCustomUrlInput] = useState<string>('');
  const [isSubmittingCustomUrl, setIsSubmittingCustomUrl] = useState<boolean>(false);

  // Cache buster for live image updates
  const [cacheBust, setCacheBust] = useState<number>(Date.now());

  // Load configured item images
  const loadImages = useCallback(async () => {
    setIsLoadingImages(true);
    try {
      const imgs = await fetchItemImages(session, media.id);
      setCurrentImages(imgs);
      setCacheBust(Date.now());
    } catch (e) {
      console.warn('Failed to load item images:', e);
    } finally {
      setIsLoadingImages(false);
    }
  }, [session, media.id]);

  useEffect(() => {
    if (isOpen) {
      setView('overview');
      loadImages();
    }
  }, [isOpen, loadImages]);

  // Load remote images when entering search view or changing search filters
  const loadRemoteImages = useCallback(async (type: string, includeAll: boolean) => {
    setIsLoadingRemote(true);
    try {
      const res = await fetchRemoteImages(session, media.id, type, includeAll);
      setRemoteImages(res.Images || []);
      setAvailableProviders(['All', ...(res.Providers || [])]);
    } catch (e) {
      console.warn('Failed to scrape remote images:', e);
      setRemoteImages([]);
    } finally {
      setIsLoadingRemote(false);
    }
  }, [session, media.id]);

  useEffect(() => {
    if (isOpen && view === 'search') {
      loadRemoteImages(searchType, allLanguages);
    }
  }, [isOpen, view, searchType, allLanguages, loadRemoteImages]);

  if (!isOpen) return null;

  // Handle open search pre-filtered to a specific image type
  const handleOpenSearch = (type: string) => {
    setSearchType(type);
    setSelectedProvider('All');
    setView('search');
  };

  // Handle image download and apply
  const handleDownloadImage = async (img: RemoteImageInfo) => {
    setDownloadingUrl(img.Url);
    try {
      const success = await downloadRemoteImage(
        session,
        media.id,
        img.Type || searchType,
        img.Url,
        img.ProviderName
      );
      if (success) {
        setDownloadSuccessUrl(img.Url);
        setTimeout(() => setDownloadSuccessUrl(null), 2500);
        await loadImages();
        onImageUpdated?.(media.id);
      }
    } catch (e) {
      console.error('Failed to download image:', e);
    } finally {
      setDownloadingUrl(null);
    }
  };

  // Handle custom URL download
  const handleApplyCustomUrl = async () => {
    if (!customUrlType || !customUrlInput.trim()) return;
    setIsSubmittingCustomUrl(true);
    try {
      const success = await downloadRemoteImage(
        session,
        media.id,
        customUrlType,
        customUrlInput.trim()
      );
      if (success) {
        setCustomUrlType(null);
        setCustomUrlInput('');
        await loadImages();
        onImageUpdated?.(media.id);
      }
    } catch (e) {
      console.error('Failed to apply custom image URL:', e);
    } finally {
      setIsSubmittingCustomUrl(false);
    }
  };

  // Handle image deletion
  const handleDeleteImage = async (imageType: string, imageIndex?: number) => {
    const key = `${imageType}_${imageIndex ?? 0}`;
    setDeletingKey(key);
    try {
      const success = await deleteItemImage(session, media.id, imageType, imageIndex);
      if (success) {
        await loadImages();
        onImageUpdated?.(media.id);
      }
    } catch (e) {
      console.error('Failed to delete image:', e);
    } finally {
      setDeletingKey(null);
    }
  };

  // Filtered remote images
  const filteredRemoteImages = remoteImages.filter((img) => {
    if (selectedProvider !== 'All' && img.ProviderName !== selectedProvider) {
      return false;
    }
    return true;
  });

  // Separate standard images and backdrops
  const standardImages = currentImages.filter((img) => img.ImageType !== 'Backdrop');
  const backdropImages = currentImages.filter((img) => img.ImageType === 'Backdrop');

  return (
    <div className="fixed inset-0 z-[100] flex items-center justify-center p-3 sm:p-6 bg-black/85 backdrop-blur-md animate-in fade-in duration-200">
      <div className="relative w-full max-w-6xl max-h-[92vh] flex flex-col rounded-2xl bg-[#101014] border border-white/10 shadow-2xl overflow-hidden text-white">
        {/* Top Header Bar matching Jellyfin */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/10 bg-[#141418] shrink-0">
          <div className="flex items-center gap-3">
            {view === 'search' ? (
              <button
                onClick={() => setView('overview')}
                className="flex items-center gap-2 text-zinc-300 hover:text-white transition-colors group"
                title="Back to Edit Images"
              >
                <ArrowLeft className="w-5 h-5 group-hover:-translate-x-0.5 transition-transform" />
                <span className="text-base font-semibold">Search</span>
              </button>
            ) : (
              <div className="flex items-center gap-2">
                <button
                  onClick={onClose}
                  className="p-1 -ml-1 rounded-full hover:bg-white/10 text-zinc-300 hover:text-white transition-colors"
                  title="Close"
                >
                  <ArrowLeft className="w-5 h-5" />
                </button>
                <span className="text-base font-semibold text-white">Edit Images</span>
              </div>
            )}

            <span className="text-xs text-zinc-400 font-medium truncate max-w-sm sm:max-w-md ml-2 border-l border-white/10 pl-3">
              {media.title} {media.year ? `(${media.year})` : ''}
            </span>
          </div>

          <button
            onClick={onClose}
            className="p-1.5 rounded-full hover:bg-white/10 text-zinc-400 hover:text-white transition-colors"
            title="Close"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Modal Body */}
        <div className="flex-1 overflow-y-auto p-6 sm:p-8 no-scrollbar">
          {view === 'overview' ? (
            /* OVERVIEW: CURRENT IMAGES MANAGER (Matches Jellyfin Screenshot 2) */
            <div className="flex flex-col gap-10">
              {/* Category 1: Standard Images (Logo, Thumb, Primary, etc.) */}
              <div className="flex flex-col gap-4">
                <div className="flex items-center gap-2.5">
                  <span className="text-sm font-semibold text-white">
                    Images
                  </span>
                  <button
                    onClick={() => handleOpenSearch('Primary')}
                    className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 text-white flex items-center justify-center transition-colors"
                    title="Search images online"
                  >
                    <Search className="w-3.5 h-3.5" />
                  </button>
                  <button
                    onClick={() => setCustomUrlType('Primary')}
                    className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 text-white flex items-center justify-center transition-colors"
                    title="Add image via direct URL"
                  >
                    <Plus className="w-3.5 h-3.5" />
                  </button>
                </div>

                {isLoadingImages ? (
                  <div className="py-16 flex items-center justify-center gap-3 text-xs font-mono text-zinc-400">
                    <Loader2 className="w-5 h-5 animate-spin text-white" />
                    <span>Loading images...</span>
                  </div>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-6">
                    {standardImages.map((img) => {
                      const imgUrl = `${session.serverUrl}/Items/${media.id}/Images/${img.ImageType}?maxWidth=600&tag=${img.ImageTag || ''}&t=${cacheBust}`;
                      const key = `${img.ImageType}_${img.ImageIndex ?? 0}`;
                      const isDeleting = deletingKey === key;

                      return (
                        <div
                          key={key}
                          className="flex flex-col rounded-xl overflow-hidden bg-[#141418] border border-white/10 hover:border-white/25 transition-all shadow-lg"
                        >
                          {/* Image preview box */}
                          <div className="relative aspect-[16/10] bg-black/60 flex items-center justify-center overflow-hidden">
                            <img
                              src={imgUrl}
                              alt={img.ImageType}
                              className={`w-full h-full drop-shadow-md ${
                                img.ImageType === 'Logo'
                                  ? 'object-contain p-4'
                                  : img.ImageType === 'Primary'
                                  ? 'object-contain p-1.5'
                                  : 'object-cover'
                              }`}
                              onError={(e) => {
                                if (media.posterUrl) {
                                  (e.target as HTMLImageElement).src = media.posterUrl;
                                }
                              }}
                            />
                          </div>

                          {/* Info & Actions Footer matching Jellyfin */}
                          <div className="py-3 px-2 flex flex-col items-center justify-center text-center bg-[#101014] border-t border-white/5">
                            <span className="text-xs font-semibold text-white">
                              {img.ImageType}
                            </span>
                            <span className="text-[11px] font-mono text-zinc-400 mt-0.5">
                              {img.Width && img.Height
                                ? `${img.Width} X ${img.Height}`
                                : 'Original'}
                            </span>

                            <div className="flex items-center justify-center gap-4 mt-2 text-zinc-400">
                              <button
                                onClick={() => handleOpenSearch(img.ImageType)}
                                className="p-1 hover:text-white transition-colors"
                                title={`Search online for ${img.ImageType}`}
                              >
                                <Search className="w-3.5 h-3.5" />
                              </button>
                              <button
                                onClick={() => handleDeleteImage(img.ImageType, img.ImageIndex)}
                                disabled={isDeleting}
                                className="p-1 hover:text-rose-400 transition-colors disabled:opacity-50"
                                title={`Delete ${img.ImageType}`}
                              >
                                {isDeleting ? (
                                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                                ) : (
                                  <Trash2 className="w-3.5 h-3.5" />
                                )}
                              </button>
                            </div>
                          </div>
                        </div>
                      );
                    })}

                    {/* Quick Add Missing Essential Types */}
                    {!standardImages.some((i) => i.ImageType === 'Logo') && (
                      <button
                        onClick={() => handleOpenSearch('Logo')}
                        className="flex flex-col items-center justify-center gap-2 p-6 rounded-xl border border-dashed border-white/15 hover:border-white/40 bg-white/[0.02] hover:bg-white/[0.05] transition-all text-zinc-400 hover:text-white aspect-[16/10]"
                      >
                        <Plus className="w-5 h-5 stroke-[2]" />
                        <span className="text-xs font-medium">Add Logo</span>
                      </button>
                    )}

                    {!standardImages.some((i) => i.ImageType === 'Primary') && (
                      <button
                        onClick={() => handleOpenSearch('Primary')}
                        className="flex flex-col items-center justify-center gap-2 p-6 rounded-xl border border-dashed border-white/15 hover:border-white/40 bg-white/[0.02] hover:bg-white/[0.05] transition-all text-zinc-400 hover:text-white aspect-[16/10]"
                      >
                        <Plus className="w-5 h-5 stroke-[2]" />
                        <span className="text-xs font-medium">Add Primary Poster</span>
                      </button>
                    )}
                  </div>
                )}
              </div>

              {/* Category 2: Backdrops */}
              <div className="flex flex-col gap-4">
                <div className="flex items-center gap-2.5">
                  <span className="text-sm font-semibold text-white">
                    Backdrops
                  </span>
                  <button
                    onClick={() => handleOpenSearch('Backdrop')}
                    className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 text-white flex items-center justify-center transition-colors"
                    title="Search backdrops online"
                  >
                    <Search className="w-3.5 h-3.5" />
                  </button>
                  <button
                    onClick={() => setCustomUrlType('Backdrop')}
                    className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 text-white flex items-center justify-center transition-colors"
                    title="Add backdrop via URL"
                  >
                    <Plus className="w-3.5 h-3.5" />
                  </button>
                </div>

                {isLoadingImages ? (
                  <div className="py-12 flex items-center justify-center text-xs font-mono text-zinc-400">
                    <Loader2 className="w-4 h-4 animate-spin text-white mr-2" />
                    <span>Loading backdrops...</span>
                  </div>
                ) : backdropImages.length === 0 ? (
                  <div className="py-12 text-center flex flex-col items-center justify-center gap-3 border border-dashed border-white/10 rounded-xl p-8">
                    <p className="text-xs font-mono text-zinc-400">
                      No backdrops currently registered for this media item.
                    </p>
                    <button
                      onClick={() => handleOpenSearch('Backdrop')}
                      className="px-4 py-2 rounded-xl bg-white/10 hover:bg-white/20 text-white font-medium text-xs transition-all flex items-center gap-2"
                    >
                      <Search className="w-3.5 h-3.5" />
                      <span>Search Backdrops</span>
                    </button>
                  </div>
                ) : (
                  <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-6">
                    {backdropImages.map((img, idx) => {
                      const imgUrl = `${session.serverUrl}/Items/${media.id}/Images/Backdrop/${img.ImageIndex ?? idx}?maxWidth=800&tag=${img.ImageTag || ''}&t=${cacheBust}`;
                      const key = `Backdrop_${img.ImageIndex ?? idx}`;
                      const isDeleting = deletingKey === key;

                      return (
                        <div
                          key={key}
                          className="flex flex-col rounded-xl overflow-hidden bg-[#141418] border border-white/10 hover:border-white/25 transition-all shadow-lg"
                        >
                          <div className="relative aspect-[16/10] bg-black/60 overflow-hidden">
                            <img
                              src={imgUrl}
                              alt={`Backdrop ${idx + 1}`}
                              className="w-full h-full object-cover"
                            />
                          </div>

                          <div className="py-3 px-2 flex flex-col items-center justify-center text-center bg-[#101014] border-t border-white/5">
                            <span className="text-xs font-semibold text-white">
                              Backdrop
                            </span>
                            <span className="text-[11px] font-mono text-zinc-400 mt-0.5">
                              {img.Width && img.Height
                                ? `${img.Width} X ${img.Height}`
                                : 'Original'}
                            </span>

                            <div className="flex items-center justify-center gap-4 mt-2 text-zinc-400">
                              <button
                                onClick={() => handleOpenSearch('Backdrop')}
                                className="p-1 hover:text-white transition-colors"
                                title="Search backdrops online"
                              >
                                <Search className="w-3.5 h-3.5" />
                              </button>
                              <button
                                onClick={() => handleDeleteImage('Backdrop', img.ImageIndex ?? idx)}
                                disabled={isDeleting}
                                className="p-1 hover:text-rose-400 transition-colors disabled:opacity-50"
                                title="Delete backdrop"
                              >
                                {isDeleting ? (
                                  <Loader2 className="w-3.5 h-3.5 animate-spin" />
                                ) : (
                                  <Trash2 className="w-3.5 h-3.5" />
                                )}
                              </button>
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          ) : (
            /* SEARCH ONLINE: SCRAPE AND DOWNLOAD REMOTE IMAGES (Matches Jellyfin Screenshot 3 & 4) */
            <div className="flex flex-col gap-6">
              {/* Filter Row matching Jellyfin Screenshot 3 & 4 */}
              <div className="flex flex-wrap items-end gap-5 py-1 px-1">
                {/* Source Filter Dropdown */}
                <div className="flex flex-col gap-1.5">
                  <label className="text-xs font-semibold text-zinc-400">Source</label>
                  <div className="relative">
                    <select
                      value={selectedProvider}
                      onChange={(e) => setSelectedProvider(e.target.value)}
                      className="h-9 min-w-[130px] appearance-none rounded-lg bg-[#202026] border border-white/15 px-3 pr-8 text-xs font-medium text-white focus:outline-none focus:border-white/40 cursor-pointer"
                    >
                      {availableProviders.map((p) => (
                        <option key={p} value={p}>
                          {p}
                        </option>
                      ))}
                    </select>
                    <ChevronDown className="w-3.5 h-3.5 text-zinc-400 absolute right-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                  </div>
                </div>

                {/* Type Filter Dropdown matching Screenshot 4 */}
                <div className="flex flex-col gap-1.5">
                  <label className="text-xs font-semibold text-zinc-400">Type</label>
                  <div className="relative">
                    <select
                      value={searchType}
                      onChange={(e) => setSearchType(e.target.value)}
                      className="h-9 min-w-[130px] appearance-none rounded-lg bg-[#202026] border border-white/15 px-3 pr-8 text-xs font-medium text-white focus:outline-none focus:border-white/40 cursor-pointer"
                    >
                      {IMAGE_TYPES.map((t) => (
                        <option key={t} value={t}>
                          {t === 'BoxRear' ? 'Box (rear)' : t}
                        </option>
                      ))}
                    </select>
                    <ChevronDown className="w-3.5 h-3.5 text-zinc-400 absolute right-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                  </div>
                </div>

                {/* Count indicator */}
                <div className="h-9 flex items-center text-xs font-mono text-zinc-400 px-1">
                  {filteredRemoteImages.length > 0
                    ? `1-${filteredRemoteImages.length} of ${remoteImages.length}`
                    : `${remoteImages.length} found`}
                </div>

                {/* All Languages Checkbox */}
                <label className="h-9 flex items-center gap-2 cursor-pointer text-xs font-medium text-zinc-300 hover:text-white select-none">
                  <input
                    type="checkbox"
                    checked={allLanguages}
                    onChange={(e) => setAllLanguages(e.target.checked)}
                    className="w-4 h-4 rounded bg-[#202026] border-white/20 text-white focus:ring-0 cursor-pointer"
                  />
                  <span>All languages</span>
                </label>
              </div>

              {/* Scraped Images Grid */}
              {isLoadingRemote ? (
                <div className="py-24 flex flex-col items-center justify-center gap-3 text-xs font-mono text-zinc-400">
                  <Loader2 className="w-8 h-8 animate-spin text-white" />
                  <span>Loading remote {searchType} images...</span>
                </div>
              ) : filteredRemoteImages.length === 0 ? (
                <div className="py-24 text-center flex flex-col items-center justify-center gap-3">
                  <p className="text-sm font-semibold text-zinc-300">
                    No remote {searchType} images found for this title.
                  </p>
                  <p className="text-xs text-zinc-500 max-w-sm">
                    Try changing the image type filter or toggling "All languages" to search across international providers.
                  </p>
                </div>
              ) : (
                <div
                  className={`grid gap-4 sm:gap-5 ${
                    searchType === 'Primary' || searchType === 'Box'
                      ? 'grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6'
                      : searchType === 'Logo' || searchType === 'Clearart'
                      ? 'grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4'
                      : 'grid-cols-1 sm:grid-cols-2 md:grid-cols-3'
                  }`}
                >
                  {filteredRemoteImages.map((img, i) => {
                    const isDownloading = downloadingUrl === img.Url;
                    const isSuccess = downloadSuccessUrl === img.Url;

                    const ratingText =
                      img.CommunityRating !== undefined && img.CommunityRating > 0
                        ? `${img.CommunityRating.toFixed(1)}${
                            img.VoteCount ? ` • ${img.VoteCount} votes` : ''
                          }`
                        : 'Unrated';

                    return (
                      <div
                        key={img.Url + i}
                        className="flex flex-col rounded-xl overflow-hidden bg-[#141418] border border-white/10 group hover:border-white/30 transition-all shadow-lg"
                      >
                        {/* Image Preview Box */}
                        <div
                          className={`relative bg-black/60 flex items-center justify-center overflow-hidden ${
                            searchType === 'Primary' || searchType === 'Box'
                              ? 'aspect-[2/3]'
                              : searchType === 'Logo' || searchType === 'Clearart'
                              ? 'aspect-[16/10] p-4'
                              : 'aspect-video'
                          }`}
                        >
                          <img
                            src={img.ThumbnailUrl || img.Url}
                            alt={`${img.ProviderName} image`}
                            loading="lazy"
                            className={`w-full h-full group-hover:scale-105 transition-transform duration-300 ${
                              searchType === 'Logo' || searchType === 'Clearart'
                                ? 'object-contain'
                                : 'object-cover'
                            }`}
                          />
                        </div>

                        {/* Card Info & Centered Download Icon Footer */}
                        <div className="p-3 flex-1 flex flex-col justify-between items-center text-center bg-[#101014] border-t border-white/5">
                          <div className="flex flex-col items-center w-full">
                            <span className="text-xs font-bold text-white truncate max-w-full">
                              {img.ProviderName || 'TheMovieDb'}
                            </span>
                            <span className="text-[10px] text-zinc-400 font-mono mt-0.5">
                              {img.Width && img.Height
                                ? `${img.Width} × ${img.Height}`
                                : ''}
                              {img.Language ? ` • ${img.Language}` : ''}
                            </span>
                            <span className="text-[10px] text-zinc-400 font-mono mt-0.5 h-4 flex items-center justify-center">
                              {ratingText}
                            </span>
                          </div>

                          {/* Centered Download / Apply Action matching Jellyfin */}
                          <button
                            onClick={() => handleDownloadImage(img)}
                            disabled={isDownloading}
                            className={`mt-2 p-2 rounded-full transition-all active:scale-95 flex items-center justify-center ${
                              isSuccess
                                ? 'bg-emerald-500/20 text-emerald-400 hover:bg-emerald-500/30'
                                : 'hover:bg-white/10 text-zinc-300 hover:text-white'
                            }`}
                            title="Download & apply this image"
                          >
                            {isDownloading ? (
                              <Loader2 className="w-4 h-4 animate-spin text-white" />
                            ) : isSuccess ? (
                              <Check className="w-4 h-4 text-emerald-400 stroke-[3]" />
                            ) : (
                              <CloudDownload className="w-4 h-4" />
                            )}
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Direct Image URL Prompt Modal */}
      {customUrlType && (
        <div className="fixed inset-0 z-[110] flex items-center justify-center p-4 bg-black/80 backdrop-blur-sm animate-in fade-in duration-150">
          <div className="w-full max-w-md rounded-2xl bg-[#141418] border border-white/15 p-6 shadow-2xl flex flex-col gap-4 text-white">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-white">
                Add {customUrlType} Image via URL
              </h3>
              <button
                onClick={() => setCustomUrlType(null)}
                className="p-1 rounded-lg hover:bg-white/10 text-zinc-400 hover:text-white"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <p className="text-xs text-zinc-400 leading-relaxed">
              Enter any direct image URL (PNG, JPG, WebP) to download and set directly on your Jellyfin server.
            </p>

            <input
              type="url"
              placeholder="https://image.tmdb.org/t/p/original/..."
              value={customUrlInput}
              onChange={(e) => setCustomUrlInput(e.target.value)}
              className="w-full px-3.5 py-2.5 rounded-xl bg-black/50 border border-white/20 text-xs text-white placeholder-zinc-500 focus:outline-none focus:border-white"
              autoFocus
            />

            <div className="flex items-center justify-end gap-2.5 pt-2">
              <button
                onClick={() => setCustomUrlType(null)}
                className="px-4 py-2 rounded-xl text-xs font-medium text-zinc-400 hover:text-white hover:bg-white/5"
              >
                Cancel
              </button>
              <button
                onClick={handleApplyCustomUrl}
                disabled={isSubmittingCustomUrl || !customUrlInput.trim()}
                className="px-5 py-2 rounded-xl text-xs font-semibold bg-white text-black hover:bg-zinc-200 transition-all active:scale-95 disabled:opacity-50 flex items-center gap-2"
              >
                {isSubmittingCustomUrl ? (
                  <>
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    <span>Downloading...</span>
                  </>
                ) : (
                  <span>Apply Image</span>
                )}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default EditImagesModal;
