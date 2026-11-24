import React, { useState, useEffect, useCallback, useMemo, useRef } from 'react';
import { PlayerTopNav } from './components/PlayerTopNav';
import { QuickSearchModal } from './components/QuickSearchModal';
import { HeroMediaBanner } from './components/HeroMediaBanner';
import { ContinueWatchingRow } from './components/ContinueWatchingRow';
import { RecentlyAddedFeed } from './components/RecentlyAddedFeed';
import { MoviesCatalogView } from './components/MoviesCatalogView';
import { ShowsCatalogView } from './components/ShowsCatalogView';
import { YouTubeCatalogView } from './components/YouTubeCatalogView';
import { MusicCatalogView } from './components/MusicCatalogView';
import { MediaDetailsPage } from './components/MediaDetailsPage';
import { SettingsModal } from './components/SettingsModal';
import { ProfileSwitcherModal } from './components/ProfileSwitcherModal';
import { StartupWizardModal } from './components/StartupWizardModal';
import { EditImagesModal } from './components/EditImagesModal';
import { ServerDashboardModal } from './components/ServerDashboardModal';
import { MediaContextMenuProvider } from './context/MediaContextMenuContext';
import { MediaItem, LibraryView } from './types/media';
import { useSpatialNav } from './hooks/useSpatialNav';
import {
  getStoredSession,
  saveSession,
  clearSession,
  authenticateJellyfin,
  fetchUserViews,
  fetchUserResumeItems,
  fetchUserNextUpItems,
  fetchUserRecentlyAddedItems,
  fetchUserLibraryItems,
  resolvePlayableItem,
  launchNativeMpv,
  setItemWatchedStatus,
  setItemFavoriteStatus,
  fetchItemDetails,
  PlaybackOptions,
  JellyfinSession,
  JellyfinServer,
  validateSessionToken,
  removeSavedSession,
  getSavedServers,
  getSavedSessions,
} from './services/jellyfinApi';
import { Loader2, CheckCircle2, Film, Tv, Lock } from 'lucide-react';

const getInitialDetailsMedia = (): MediaItem | null => {
  try {
    const hash = window.location.hash;
    const rawStored = sessionStorage.getItem('crustyfin_active_details_item');
    if (rawStored) {
      const parsed = JSON.parse(rawStored) as MediaItem;
      if (parsed && parsed.id) {
        if (hash.startsWith('#/details/')) {
          const hashId = hash.slice(10);
          if (hashId === parsed.id) {
            return parsed;
          }
        } else {
          return parsed;
        }
      }
    }
    if (hash.startsWith('#/details/')) {
      const hashId = hash.slice(10);
      if (hashId) {
        return {
          id: hashId,
          title: 'Loading...',
          year: new Date().getFullYear(),
          rating: '',
          resolution: '1080p',
          audioCodec: '',
          durationMinutes: 0,
          overview: '',
          genres: [],
          backdropUrl: '',
          posterUrl: '',
          directPlaySupported: false,
        };
      }
    }
  } catch (e) {
    console.warn('Could not restore details item:', e);
  }
  return null;
};

const getInitialViewId = (): string => {
  try {
    return sessionStorage.getItem('crustyfin_active_view_id') || 'all';
  } catch {
    return 'all';
  }
};

const getInitialCollectionType = (): string | undefined => {
  try {
    return sessionStorage.getItem('crustyfin_active_collection_type') || undefined;
  } catch {
    return undefined;
  }
};

export const App: React.FC = () => {
  const [session, setSession] = useState<JellyfinSession | null>(getStoredSession);
  const [sessionAuthFailed, setSessionAuthFailed] = useState<boolean>(false);
  const [views, setViews] = useState<LibraryView[]>([
    { id: 'movies', name: 'Movies', collectionType: 'movies' },
    { id: 'tvshows', name: 'TV Shows', collectionType: 'tvshows' },
  ]);
  const [selectedViewId, setSelectedViewId] = useState<string>(getInitialViewId);
  const [selectedCollectionType, setSelectedCollectionType] = useState<string | undefined>(getInitialCollectionType);
  const [activeNavId, setActiveNavId] = useState<string>('');
  const [isSettingsOpen, setIsSettingsOpen] = useState<boolean>(false);
  const [isProfileSwitcherOpen, setIsProfileSwitcherOpen] = useState<boolean>(false);
  const [profileSwitcherInitialView, setProfileSwitcherInitialView] = useState<'profiles' | 'servers'>('profiles');
  const [isSearchOpen, setIsSearchOpen] = useState<boolean>(false);
  const [isServerDashboardOpen, setIsServerDashboardOpen] = useState<boolean>(false);

  // Global Ctrl+K / Cmd+K listener for quick search
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setIsSearchOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, []);

  // Dedicated Detailed Page Navigation State (restored on refresh)
  const [selectedMediaForDetails, setSelectedMediaForDetails] = useState<MediaItem | null>(getInitialDetailsMedia);

  const handleOpenDetails = useCallback((media: MediaItem) => {
    setSelectedMediaForDetails(media);
    try {
      sessionStorage.setItem('crustyfin_active_details_item', JSON.stringify(media));
      sessionStorage.setItem('crustyfin_active_details_id', media.id);
    } catch (e) {
      console.warn('Failed to save details media to sessionStorage:', e);
    }
    window.location.hash = `#/details/${media.id}`;
  }, []);

  const handleCloseDetails = useCallback(() => {
    setSelectedMediaForDetails(null);
    try {
      sessionStorage.removeItem('crustyfin_active_details_item');
      sessionStorage.removeItem('crustyfin_active_details_id');
    } catch {}
    if (window.location.hash.startsWith('#/details')) {
      try {
        history.replaceState(null, '', window.location.pathname + window.location.search);
      } catch {
        window.location.hash = '';
      }
    }
  }, []);

  // Ensure hash matches initial state if restored from sessionStorage
  useEffect(() => {
    if (selectedMediaForDetails && !window.location.hash.startsWith('#/details/')) {
      window.location.hash = `#/details/${selectedMediaForDetails.id}`;
    }
  }, []);

  // Listen for browser Back/Forward (Alt+Left, Alt+Right, or popstate)
  useEffect(() => {
    const handleHashOrPopState = () => {
      const hash = window.location.hash;
      if (!hash.startsWith('#/details/')) {
        setSelectedMediaForDetails(null);
        try {
          sessionStorage.removeItem('crustyfin_active_details_item');
          sessionStorage.removeItem('crustyfin_active_details_id');
        } catch {}
      } else {
        const hashId = hash.slice(10);
        if (hashId && (!selectedMediaForDetails || selectedMediaForDetails.id !== hashId)) {
          const raw = sessionStorage.getItem('crustyfin_active_details_item');
          if (raw) {
            try {
              const parsed = JSON.parse(raw);
              if (parsed.id === hashId) {
                setSelectedMediaForDetails(parsed);
                return;
              }
            } catch {}
          }
          setSelectedMediaForDetails({
            id: hashId,
            title: 'Loading...',
            year: new Date().getFullYear(),
            rating: '',
            resolution: '1080p',
            audioCodec: '',
            durationMinutes: 0,
            overview: '',
            genres: [],
            backdropUrl: '',
            posterUrl: '',
            directPlaySupported: false,
          });
        }
      }
    };

    window.addEventListener('hashchange', handleHashOrPopState);
    window.addEventListener('popstate', handleHashOrPopState);
    return () => {
      window.removeEventListener('hashchange', handleHashOrPopState);
      window.removeEventListener('popstate', handleHashOrPopState);
    };
  }, [selectedMediaForDetails]);

  // Keep sessionStorage in sync whenever selectedMediaForDetails updates
  useEffect(() => {
    if (selectedMediaForDetails) {
      try {
        sessionStorage.setItem('crustyfin_active_details_item', JSON.stringify(selectedMediaForDetails));
        sessionStorage.setItem('crustyfin_active_details_id', selectedMediaForDetails.id);
      } catch {}
    }
  }, [selectedMediaForDetails]);

  // Real items from server segregated by category
  const [resumeItems, setResumeItems] = useState<MediaItem[]>([]);
  const [nextUpItems, setNextUpItems] = useState<MediaItem[]>([]);
  const [allMovies, setAllMovies] = useState<MediaItem[]>([]);
  const [allShows, setAllShows] = useState<MediaItem[]>([]);
  const [recentlyAddedMovies, setRecentlyAddedMovies] = useState<MediaItem[]>([]);
  const [recentlyAddedShows, setRecentlyAddedShows] = useState<MediaItem[]>([]);
  const [allYouTube, setAllYouTube] = useState<MediaItem[]>([]);
  const [allMusic, setAllMusic] = useState<MediaItem[]>([]);
  const [libraryItems, setLibraryItems] = useState<MediaItem[]>([]);
  const [isLoadingMedia, setIsLoadingMedia] = useState<boolean>(false);
  const [playbackToast, setPlaybackToast] = useState<string | null>(null);
  const [mediaForEditImages, setMediaForEditImages] = useState<MediaItem | null>(null);
  const [refreshEpoch, setRefreshEpoch] = useState<number>(0);
  const [isStartupWizardOpen, setIsStartupWizardOpen] = useState<boolean>(false);

  const { controllerConnected } = useSpatialNav(activeNavId, setActiveNavId);

  // Validate stored session on mount
  const didInitialAuthRef = useRef(false);

  useEffect(() => {
    if (didInitialAuthRef.current) return;
    didInitialAuthRef.current = true;

    const savedServers = getSavedServers();
    if (savedServers.length === 0) {
      // First startup with no saved servers: show the startup wizard
      setIsStartupWizardOpen(true);
    } else if (session && session.token && session.serverUrl) {
      validateSessionToken(session.serverUrl, session.token).then((isValid) => {
        if (!isValid) {
          console.warn('Stored session token expired or invalid.');
          clearSession(false);
          setSession(null);
          setSessionAuthFailed(true);
        }
      });
    } else {
      // Saved servers exist, but no active session -> open profile switcher
      setProfileSwitcherInitialView('servers');
      setIsProfileSwitcherOpen(true);
    }
  }, [session]);

  // Handle ESC key to exit details page
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && selectedMediaForDetails) {
        handleCloseDetails();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [selectedMediaForDetails, handleCloseDetails]);

  // Dedicated Library View identifiers
  const movieView = useMemo(
    () =>
      views.find(
        (v) =>
          v.name.toLowerCase() === 'movies' ||
          (v.collectionType === 'movies' && !v.name.toLowerCase().includes('youtube'))
      ),
    [views]
  );
  const tvView = useMemo(
    () =>
      views.find(
        (v) => v.collectionType === 'tvshows' || v.name.toLowerCase().includes('shows')
      ),
    [views]
  );
  const youtubeView = useMemo(
    () => views.find((v) => v.name.toLowerCase().includes('youtube')),
    [views]
  );
  const musicView = useMemo(
    () =>
      views.find(
        (v) => v.collectionType === 'music' || v.name.toLowerCase().includes('music')
      ),
    [views]
  );

  // Fetch full libraries strictly segregated by ParentId
  const loadContent = useCallback(
    async (currentSession: JellyfinSession) => {
      setIsLoadingMedia(true);
      try {
        // 1. Validate session token with server
        const isValid = await validateSessionToken(currentSession.serverUrl, currentSession.token);
        if (!isValid) {
          console.warn('Session token invalid or expired for:', currentSession.username);
          setSessionAuthFailed(true);
          removeSavedSession(currentSession.userId, currentSession.serverUrl);
          removeSavedSession(currentSession.username, currentSession.serverUrl);
          setResumeItems([]);
          setNextUpItems([]);
          setRecentlyAddedMovies([]);
          setRecentlyAddedShows([]);
          setAllMovies([]);
          setAllShows([]);
          setAllYouTube([]);
          setAllMusic([]);
          setLibraryItems([]);
          setIsLoadingMedia(false);
          return;
        }

        setSessionAuthFailed(false);

        // 2. Fetch user's views directly for this session
        const userViews = await fetchUserViews(currentSession).catch((err) => {
          console.warn('fetchUserViews error:', err);
          return [];
        });

        if (userViews.length > 0) {
          setViews(userViews);
        }

        const effectiveViews = userViews.length > 0 ? userViews : views;
        const mId = effectiveViews.find(
          (v) =>
            v.name.toLowerCase() === 'movies' ||
            (v.collectionType === 'movies' && !v.name.toLowerCase().includes('youtube'))
        )?.id;
        const tId = effectiveViews.find(
          (v) => v.collectionType === 'tvshows' || v.name.toLowerCase().includes('shows')
        )?.id;
        const yId = effectiveViews.find((v) => v.name.toLowerCase().includes('youtube'))?.id;
        const muId = effectiveViews.find(
          (v) => v.collectionType === 'music' || v.name.toLowerCase().includes('music')
        )?.id;

        const [resumes, nextUps, movies, shows, recentMovies, recentShows, youtube, music] = await Promise.all([
          fetchUserResumeItems(currentSession).catch((err) => {
            console.warn('fetchUserResumeItems error:', err);
            return [];
          }),
          fetchUserNextUpItems(currentSession).catch((err) => {
            console.warn('fetchUserNextUpItems error:', err);
            return [];
          }),
          // Movies: pass movieView id to prevent YouTube videos from leaking into movies
          fetchUserLibraryItems(currentSession, mId, 'movies', 500).catch((err) => {
            console.warn('fetchUserLibraryItems movies error:', err);
            return [];
          }),
          // TV Shows
          fetchUserLibraryItems(currentSession, tId, 'tvshows', 100).catch((err) => {
            console.warn('fetchUserLibraryItems shows error:', err);
            return [];
          }),
          // Recently added movies
          fetchUserRecentlyAddedItems(currentSession, 24, 'Movie').catch((err) => {
            console.warn('fetchUserRecentlyAddedItems movies error:', err);
            return [];
          }),
          // Recently added shows
          fetchUserRecentlyAddedItems(currentSession, 24, 'Series').catch((err) => {
            console.warn('fetchUserRecentlyAddedItems shows error:', err);
            return [];
          }),
          // YouTube: dedicated folder
          fetchUserLibraryItems(currentSession, yId, 'youtube', 200).catch((err) => {
            console.warn('fetchUserLibraryItems youtube error:', err);
            return [];
          }),
          // Music Albums
          fetchUserLibraryItems(currentSession, muId, 'music', 500).catch((err) => {
            console.warn('fetchUserLibraryItems music error:', err);
            return [];
          }),
        ]);

        setResumeItems(resumes || []);
        setNextUpItems(nextUps || []);
        setRecentlyAddedMovies(recentMovies || []);
        setRecentlyAddedShows(recentShows || []);

        // Filter out any YouTube video that might have matched movies
        const youtubeIds = new Set((youtube || []).map((y) => y.id));
        const cleanMovies = (movies || []).filter(
          (m) => !youtubeIds.has(m.id) && m.mediaType === 'Movie'
        );

        setAllMovies(cleanMovies.length > 0 ? cleanMovies : (movies || []));
        setAllShows(shows || []);
        setAllYouTube(youtube || []);
        setAllMusic(music || []);
      } catch (err) {
        console.warn('Could not fetch Jellyfin library items:', err);
      } finally {
        setIsLoadingMedia(false);
      }
    },
    []
  );

  useEffect(() => {
    if (session) {
      loadContent(session);
    }
  }, [session?.userId, session?.token, session?.serverUrl, session?.serverName, refreshEpoch, loadContent]);

  const showToast = (message: string) => {
    setPlaybackToast(message);
    setTimeout(() => {
      setPlaybackToast(null);
    }, 4500);
  };

  // Launch Native MPV Playback with version and audio/sub options
  const handlePlayMpv = async (media: MediaItem, options?: PlaybackOptions) => {
    if (!session) {
      showToast('Please connect to your Jellyfin server first.');
      setIsSettingsOpen(true);
      return;
    }

    try {
      showToast(`Preparing ${media.title} for MPV...`);
      const playable = await resolvePlayableItem(session, media);
      await launchNativeMpv(session, playable, options);
      showToast(`▶ MPV Playing: ${playable.seriesTitle ? `${playable.seriesTitle} - ` : ''}${playable.title}`);
    } catch (err: any) {
      console.warn('MPV launch failed:', err);
      showToast(`Playback Error: ${err?.message || err}`);
    }
  };

  // Toggle Watched Status (Optimistic UI + Jellyfin API call)
  const handleToggleWatched = async (item: MediaItem, nextPlayed: boolean) => {
    if (!session) {
      showToast('Please connect to your Jellyfin server first.');
      return;
    }

    const updateItemInList = (list: MediaItem[]) =>
      list.map((m) =>
        m.id === item.id || (m.seriesId && m.seriesId === item.id)
          ? { ...m, isPlayed: nextPlayed }
          : m
      );

    // Optimistically update all state lists
    setAllMovies((prev) => updateItemInList(prev));
    setAllShows((prev) => updateItemInList(prev));
    setRecentlyAddedMovies((prev) => updateItemInList(prev));
    setRecentlyAddedShows((prev) => updateItemInList(prev));
    setAllYouTube((prev) => updateItemInList(prev));
    setLibraryItems((prev) => updateItemInList(prev));
    setNextUpItems((prev) =>
      nextPlayed ? prev.filter((r) => r.id !== item.id) : prev
    );
    setResumeItems((prev) =>
      nextPlayed ? prev.filter((r) => r.id !== item.id) : prev
    );

    if (selectedMediaForDetails?.id === item.id) {
      setSelectedMediaForDetails((prev) => (prev ? { ...prev, isPlayed: nextPlayed } : null));
    }

    showToast(
      nextPlayed
        ? `✓ Marked "${item.title}" as watched`
        : `Marked "${item.title}" as unwatched`
    );

    try {
      await setItemWatchedStatus(session, item.id, nextPlayed);
    } catch (err: any) {
      console.warn('Failed to sync watched status with Jellyfin:', err);
    }
  };

  // Mark as favorite or unfavorite with direct Jellyfin sync
  const handleToggleFavorite = async (item: MediaItem, nextFavorite: boolean) => {
    if (!session) return;

    const updateItemFav = (list: MediaItem[]) =>
      list.map((m) =>
        m.id === item.id || (m.seriesId && m.seriesId === item.id)
          ? { ...m, isFavorite: nextFavorite }
          : m
      );

    setAllMovies((prev) => updateItemFav(prev));
    setAllShows((prev) => updateItemFav(prev));
    setRecentlyAddedMovies((prev) => updateItemFav(prev));
    setRecentlyAddedShows((prev) => updateItemFav(prev));
    setAllYouTube((prev) => updateItemFav(prev));
    setLibraryItems((prev) => updateItemFav(prev));
    setResumeItems((prev) => updateItemFav(prev));
    setNextUpItems((prev) => updateItemFav(prev));

    if (selectedMediaForDetails?.id === item.id) {
      setSelectedMediaForDetails((prev) => (prev ? { ...prev, isFavorite: nextFavorite } : null));
    }

    showToast(
      nextFavorite
        ? `♥ Added "${item.title}" to Favorites`
        : `Removed "${item.title}" from Favorites`
    );

    try {
      await setItemFavoriteStatus(session, item.id, nextFavorite);
    } catch (err: any) {
      console.warn('Failed to sync favorite status with Jellyfin:', err);
    }
  };

  const handleSelectView = (viewId: string, collectionType?: string) => {
    // When switching tabs, exit any open details page
    handleCloseDetails();
    setSelectedViewId(viewId);
    setSelectedCollectionType(collectionType);
    try {
      sessionStorage.setItem('crustyfin_active_view_id', viewId);
      if (collectionType) {
        sessionStorage.setItem('crustyfin_active_collection_type', collectionType);
      } else {
        sessionStorage.removeItem('crustyfin_active_collection_type');
      }
    } catch {}
  };

  const handleSessionUpdated = (newSession: JellyfinSession | null) => {
    setSession(newSession);
    handleCloseDetails();
    // Immediately clear previous server/profile media so old library items don't linger
    setResumeItems([]);
    setNextUpItems([]);
    setAllMovies([]);
    setAllShows([]);
    setRecentlyAddedMovies([]);
    setRecentlyAddedShows([]);
    setAllYouTube([]);
    setAllMusic([]);
    setLibraryItems([]);

    if (!newSession) {
      setViews([
        { id: 'movies', name: 'Movies', collectionType: 'movies' },
        { id: 'tvshows', name: 'TV Shows', collectionType: 'tvshows' },
      ]);
    } else {
      setRefreshEpoch((prev) => prev + 1);
    }
  };

  const handleProfileSwitched = (newSession: JellyfinSession) => {
    handleSessionUpdated(newSession);
    setSelectedViewId('all');
    try {
      sessionStorage.setItem('crustyfin_active_view_id', 'all');
      sessionStorage.removeItem('crustyfin_active_collection_type');
    } catch {}
    showToast(`✓ Connected to ${newSession.serverName || 'Jellyfin'} as ${newSession.username}`);
  };

  const handleSignOut = () => {
    clearSession(true);
    handleSessionUpdated(null);
    handleCloseDetails();
    try {
      sessionStorage.clear();
    } catch {}
    showToast('Signed out of Jellyfin profile');
  };

  const handleGlobalImageUpdated = async (mediaId: string) => {
    if (!session) return;
    try {
      const updated = await fetchItemDetails(session, mediaId);
      setAllMovies((prev) => prev.map((m) => (m.id === mediaId ? updated : m)));
      setAllShows((prev) => prev.map((s) => (s.id === mediaId ? updated : s)));
      setRecentlyAddedMovies((prev) => prev.map((r) => (r.id === mediaId ? updated : r)));
      setRecentlyAddedShows((prev) => prev.map((r) => (r.id === mediaId ? updated : r)));
      if (selectedMediaForDetails?.id === mediaId) {
        setSelectedMediaForDetails(updated);
      }
      showToast(`✓ Updated images for "${updated.title}"`);
    } catch (e) {
      console.warn('Failed to refresh updated item in App:', e);
    }
  };

  // View routing predicates with strict YouTube precedence!
  const isYouTubePage =
    selectedViewId === 'youtube' ||
    (youtubeView && selectedViewId === youtubeView.id) ||
    selectedCollectionType === 'youtube' ||
    Boolean(views.find((v) => v.id === selectedViewId)?.name.toLowerCase().includes('youtube'));

  const isMusicPage =
    selectedViewId === 'music' ||
    (musicView && selectedViewId === musicView.id) ||
    selectedCollectionType === 'music' ||
    Boolean(views.find((v) => v.id === selectedViewId)?.name.toLowerCase().includes('music'));

  const isTvPage =
    selectedViewId === 'tvshows' ||
    (tvView && selectedViewId === tvView.id) ||
    selectedCollectionType === 'tvshows';

  const isMoviesPage =
    !isYouTubePage &&
    !isMusicPage &&
    !isTvPage &&
    (selectedViewId === 'movies' ||
      (movieView && selectedViewId === movieView.id) ||
      selectedCollectionType === 'movies');

  const hasHeroBanner = Boolean(
    selectedMediaForDetails || (!isMoviesPage && !isTvPage && !isYouTubePage && !isMusicPage && selectedViewId === 'all')
  );

  // Scroll to top when opening details page
  useEffect(() => {
    if (selectedMediaForDetails) {
      window.scrollTo({ top: 0, behavior: 'instant' });
    }
  }, [selectedMediaForDetails]);

  // Launch random seed generated fresh every time the app is launched
  const launchSeedRef = useRef(Math.floor(Math.random() * 1000000));

  // Discover Filter: Watched movies or shows do NOT show up in Discover!
  const discoverUnwatchedMovies = useMemo(
    () => allMovies.filter((m) => !m.isPlayed),
    [allMovies]
  );
  const discoverUnwatchedShows = useMemo(
    () => allShows.filter((s) => !s.isPlayed),
    [allShows]
  );
  const discoverUnwatchedResume = useMemo(
    () => resumeItems.filter((r) => !r.isPlayed),
    [resumeItems]
  );

  // Spotlight featured items carousel: randomized every time there's a new launch of the app.
  // Strictly EXCLUDES movies and shows that have already been watched!
  const spotlightItems = useMemo(() => {
    const hasBackdrop = (m: MediaItem) => Boolean(m.backdropUrl && m.backdropUrl !== m.posterUrl);

    // Candidate pool exclusively from UNWATCHED sources
    const pool = [
      ...discoverUnwatchedResume,
      ...discoverUnwatchedMovies,
      ...discoverUnwatchedShows,
    ];

    const seen = new Set<string>();
    const unwatchedWithBackdrop: MediaItem[] = [];

    for (const item of pool) {
      if (!seen.has(item.id) && !item.isPlayed && hasBackdrop(item)) {
        seen.add(item.id);
        unwatchedWithBackdrop.push(item);
      }
    }

    // Fallback if backdrop detection filtered items
    if (unwatchedWithBackdrop.length === 0) {
      for (const item of pool) {
        if (!seen.has(item.id) && !item.isPlayed) {
          seen.add(item.id);
          unwatchedWithBackdrop.push(item);
        }
      }
    }

    if (unwatchedWithBackdrop.length === 0) {
      return [];
    }

    // Pseudo-random hash sort tied to the unique launch seed
    // Guarantees true randomization on every launch, while keeping slide order stable during the session
    const seed = launchSeedRef.current;
    const hash = (str: string) => {
      let h = seed;
      for (let i = 0; i < str.length; i++) {
        h = (Math.imul(31, h) + str.charCodeAt(i)) | 0;
      }
      return h;
    };

    const randomized = [...unwatchedWithBackdrop].sort((a, b) => hash(a.id) - hash(b.id));
    return randomized.slice(0, 10);
  }, [discoverUnwatchedResume, discoverUnwatchedMovies, discoverUnwatchedShows, session]);

  // Discover shelf items
  const activeResumeItems = discoverUnwatchedResume;
  const activeMovies = allMovies;
  const activeShows = allShows;

  const activeRecentlyAddedMovies = useMemo(() => {
    if (recentlyAddedMovies.length > 0) {
      return recentlyAddedMovies;
    }
    return [...allMovies]
      .sort((a, b) => {
        if (a.dateCreated && b.dateCreated) {
          return b.dateCreated.localeCompare(a.dateCreated);
        }
        return (b.year || 0) - (a.year || 0);
      })
      .slice(0, 24);
  }, [recentlyAddedMovies, allMovies]);

  const activeRecentlyAddedShows = useMemo(() => {
    if (recentlyAddedShows.length > 0) {
      return recentlyAddedShows;
    }
    return [...allShows]
      .sort((a, b) => {
        if (a.dateCreated && b.dateCreated) {
          return b.dateCreated.localeCompare(a.dateCreated);
        }
        return (b.year || 0) - (a.year || 0);
      })
      .slice(0, 24);
  }, [recentlyAddedShows, allShows]);

  return (
    <MediaContextMenuProvider session={session} onRefreshItem={handleGlobalImageUpdated}>
      <div className="min-h-screen bg-[#0D0D0F] text-white flex flex-col overflow-x-hidden antialiased selection:bg-white selection:text-black">
        {/* Top Navigation Bar with Dynamic Glass Blur & Seamless Hero Fade */}
      <header className="sticky top-0 z-40 w-full pointer-events-none">
        {/* Frosted Glass Blur & Gradient Fade Overlay */}
        <div
          className={`absolute inset-x-0 -top-6 pointer-events-none bg-gradient-to-b from-[#0D0D0F]/90 via-[#0D0D0F]/60 to-transparent backdrop-blur-md transition-all duration-300 ${
            hasHeroBanner ? 'h-36' : 'h-24'
          }`}
          style={{
            WebkitMaskImage: 'linear-gradient(to bottom, black 0%, black 50%, transparent 100%)',
            maskImage: 'linear-gradient(to bottom, black 0%, black 50%, transparent 100%)',
          }}
        />

        {/* Interactive Navbar Content */}
        <div className="relative px-6 lg:px-12 pt-3.5 pb-2.5 w-full pointer-events-auto">
          <PlayerTopNav
            views={views}
            selectedViewId={selectedViewId}
            onSelectView={handleSelectView}
            activeNavId={activeNavId}
            onSelectNav={setActiveNavId}
            session={session}
            onOpenSettings={() => setIsSettingsOpen(true)}
            onOpenProfileSwitcher={() => {
              setProfileSwitcherInitialView('profiles');
              setIsProfileSwitcherOpen(true);
            }}
            onOpenServerSwitcher={() => {
              setProfileSwitcherInitialView('servers');
              setIsProfileSwitcherOpen(true);
            }}
            onOpenSearch={() => setIsSearchOpen(true)}
            onOpenServerDashboard={() => setIsServerDashboardOpen(true)}
            controllerConnected={controllerConnected}
            onBack={selectedMediaForDetails ? handleCloseDetails : undefined}
          />
        </div>
      </header>

      {/* Zero-Height Top Sync Line (Zero Layout Shift) */}
      {isLoadingMedia && (
        <div className="fixed top-0 inset-x-0 h-0.5 z-50 overflow-hidden pointer-events-none">
          <div className="w-full h-full bg-gradient-to-r from-transparent via-white to-transparent animate-pulse" />
        </div>
      )}

      {/* Main Full-Width Stage */}
      <main
        className={`flex-1 flex flex-col w-full min-w-0 max-w-none transition-all duration-200 ${
          hasHeroBanner ? '-mt-[68px]' : ''
        }`}
      >
        {/* Dynamic Route View Rendering */}
        {sessionAuthFailed ? (
          /* SESSION EXPIRED / AUTHENTICATION FAILED SCREEN */
          <div className="flex-1 flex flex-col items-center justify-center p-8 text-center min-h-[50vh]">
            <div className="w-16 h-16 rounded-full bg-rose-500/10 border border-rose-500/30 flex items-center justify-center mb-4 text-rose-400 shadow-xl">
              <Lock className="w-8 h-8" />
            </div>
            <h2 className="text-2xl font-black text-white tracking-tight mb-2">
              Session Expired for {session?.username || 'User'}
            </h2>
            <p className="text-xs text-zinc-400 max-w-md mb-6 leading-relaxed">
              Your login session token is no longer valid on the Jellyfin server. Please sign in again or switch to another profile.
            </p>
            <div className="flex flex-wrap items-center justify-center gap-3">
              <button
                onClick={() => setIsProfileSwitcherOpen(true)}
                className="px-6 py-2.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all shadow-lg cursor-pointer active:scale-98"
              >
                Sign In / Switch Profile
              </button>
              <button
                onClick={() => {
                  setSessionAuthFailed(false);
                  setIsSettingsOpen(true);
                }}
                className="px-6 py-2.5 rounded-full bg-white/10 hover:bg-white/20 text-white font-semibold text-xs tracking-wider transition-all cursor-pointer border border-white/10 active:scale-98"
              >
                Server Settings
              </button>
            </div>
          </div>
        ) : selectedMediaForDetails ? (
          /* DEDICATED MEDIA DETAILS PAGE (FOR MOVIE, SHOW, SEASON, OR EPISODE) */
          <div className="w-full flex-1 pb-10">
            <MediaDetailsPage
              media={selectedMediaForDetails}
              session={session}
              onBack={handleCloseDetails}
              onPlay={handlePlayMpv}
              onToggleWatched={handleToggleWatched}
              onToggleFavorite={handleToggleFavorite}
              onSelectMedia={handleOpenDetails}
            />
          </div>
        ) : isMoviesPage ? (
          /* COMPLETE MOVIES LIBRARY GRID VIEW */
          <div className="px-6 lg:px-12 flex-1 pb-10">
            <MoviesCatalogView
              movies={activeMovies}
              onPlay={handlePlayMpv}
              onOpenDetails={handleOpenDetails}
              onToggleWatched={handleToggleWatched}
              onToggleFavorite={handleToggleFavorite}
              activeNavId={activeNavId}
              onSelectNav={setActiveNavId}
              isLoading={isLoadingMedia}
            />
          </div>
        ) : isTvPage ? (
          /* COMPLETE TV SHOWS GRID VIEW WITH NEXT UP */
          <div className="px-6 lg:px-12 flex-1 pb-10">
            <ShowsCatalogView
              shows={activeShows}
              nextUpItems={nextUpItems}
              onPlay={handlePlayMpv}
              onOpenDetails={handleOpenDetails}
              onToggleWatched={handleToggleWatched}
              onToggleFavorite={handleToggleFavorite}
              activeNavId={activeNavId}
              onSelectNav={setActiveNavId}
              isLoading={isLoadingMedia}
            />
          </div>
        ) : isYouTubePage ? (
          /* DEDICATED YOUTUBE ARCHIVE & CLIPS VIEW */
          <div className="px-6 lg:px-12 flex-1 pb-10">
            <YouTubeCatalogView
              videos={allYouTube}
              onPlay={handlePlayMpv}
              onOpenDetails={handleOpenDetails}
              onToggleWatched={handleToggleWatched}
              onToggleFavorite={handleToggleFavorite}
              activeNavId={activeNavId}
              onSelectNav={setActiveNavId}
              isLoading={isLoadingMedia}
            />
          </div>
        ) : isMusicPage ? (
          /* DEDICATED MUSIC ALBUMS CATALOG VIEW */
          <div className="px-6 lg:px-12 flex-1 pb-10">
            <MusicCatalogView
              albums={allMusic}
              session={session}
              parentId={musicView?.id}
              onPlay={handlePlayMpv}
              onOpenDetails={handleOpenDetails}
              onToggleWatched={handleToggleWatched}
              onToggleFavorite={handleToggleFavorite}
              activeNavId={activeNavId}
              onSelectNav={setActiveNavId}
              isLoading={isLoadingMedia}
            />
          </div>
        ) : (
          /* HOME / DISCOVER MAIN PAGE (WATCHED CONTENT STRICTLY EXCLUDED) */
          <>
            {/* Featured Hero Banner with Universal PLAY, Carousel & Details */}
            {spotlightItems.length > 0 ? (
              <HeroMediaBanner
                items={spotlightItems}
                onPlay={handlePlayMpv}
                onOpenDetails={handleOpenDetails}
                onToggleWatched={handleToggleWatched}
                onToggleFavorite={handleToggleFavorite}
                activeNavId={activeNavId}
                onSelectNav={setActiveNavId}
              />
            ) : isLoadingMedia ? (
              <div className="w-full h-[320px] sm:h-[400px] bg-zinc-900/60 border-y border-white/5 animate-pulse flex items-center justify-center my-3">
                <div className="flex items-center gap-2 text-xs font-mono text-zinc-500">
                  <Loader2 className="w-4 h-4 animate-spin text-white" />
                  <span>Loading spotlight carousel...</span>
                </div>
              </div>
            ) : null}

            {/* Discover Shelves Container */}
            <div className="px-6 lg:px-12 flex flex-col gap-8 pb-10">
              {/* Continue Watching / Resume Shelf (Unwatched only) */}
              {activeResumeItems.length > 0 && (
                <ContinueWatchingRow
                  items={activeResumeItems}
                  onPlay={handlePlayMpv}
                  onOpenDetails={handleOpenDetails}
                  onToggleWatched={handleToggleWatched}
                  onToggleFavorite={handleToggleFavorite}
                  activeNavId={activeNavId}
                  onSelectNav={setActiveNavId}
                />
              )}

              {/* Recently Added Movies Feed */}
              {activeRecentlyAddedMovies.length > 0 && (
                <RecentlyAddedFeed
                  title="Recently Added in Movies"
                  icon={<Film className="w-4 h-4 text-amber-400" />}
                  items={activeRecentlyAddedMovies}
                  onPlay={handlePlayMpv}
                  onOpenDetails={handleOpenDetails}
                  onToggleWatched={handleToggleWatched}
                  onToggleFavorite={handleToggleFavorite}
                  activeNavId={activeNavId}
                  onSelectNav={setActiveNavId}
                />
              )}

              {/* Recently Added Shows Feed */}
              {activeRecentlyAddedShows.length > 0 && (
                <RecentlyAddedFeed
                  title="Recently Added in Shows"
                  icon={<Tv className="w-4 h-4 text-amber-400" />}
                  items={activeRecentlyAddedShows}
                  onPlay={handlePlayMpv}
                  onOpenDetails={handleOpenDetails}
                  onToggleWatched={handleToggleWatched}
                  onToggleFavorite={handleToggleFavorite}
                  activeNavId={activeNavId}
                  onSelectNav={setActiveNavId}
                />
              )}

              {/* Empty State Fallback if user has no media */}
              {!isLoadingMedia &&
                spotlightItems.length === 0 &&
                activeResumeItems.length === 0 &&
                activeRecentlyAddedMovies.length === 0 &&
                activeRecentlyAddedShows.length === 0 &&
                activeMovies.length === 0 && (
                  <div className="flex-1 flex flex-col items-center justify-center p-12 text-center min-h-[35vh]">
                    <Film className="w-12 h-12 text-zinc-600 mb-3" />
                    <h3 className="text-lg font-bold text-white mb-1">
                      {session ? `No media available for ${session.username}` : 'No Jellyfin Server Connected'}
                    </h3>
                    <p className="text-xs text-zinc-400 max-w-sm mb-5 leading-relaxed">
                      {session
                        ? 'No movies or TV shows were found for this profile. You can switch profiles or refresh your library scan.'
                        : 'Connect a Jellyfin server to stream your movies, shows, and music.'}
                    </p>
                    <div className="flex items-center gap-3">
                      <button
                        onClick={() => {
                          if (!session && getSavedServers().length === 0) {
                            setIsStartupWizardOpen(true);
                          } else {
                            setProfileSwitcherInitialView('servers');
                            setIsProfileSwitcherOpen(true);
                          }
                        }}
                        className="px-5 py-2 rounded-full bg-white text-black font-bold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-colors shadow-lg cursor-pointer"
                      >
                        {session ? 'Switch Profile' : getSavedServers().length === 0 ? 'Start Setup Wizard' : 'Connect Server'}
                      </button>
                      {session && (
                        <button
                          onClick={() => loadContent(session)}
                          className="px-5 py-2 rounded-full bg-white/10 hover:bg-white/20 text-white font-medium text-xs transition-colors cursor-pointer"
                        >
                          Reload Libraries
                        </button>
                      )}
                    </div>
                  </div>
                )}
            </div>
          </>
        )}
      </main>

      {/* Playback Toast Notification */}
      {playbackToast && (
        <div className="fixed bottom-6 right-6 z-50 flex items-center gap-2.5 px-4 py-2.5 rounded-xl bg-[#17171A] border border-white/20 text-white font-mono text-xs shadow-2xl animate-in fade-in slide-in-from-bottom-2 duration-200">
          <CheckCircle2 className="w-4 h-4 text-white" />
          <span>{playbackToast}</span>
        </div>
      )}

      {/* Global Quick Search Modal (Ctrl+K) */}
      <QuickSearchModal
        isOpen={isSearchOpen}
        onClose={() => setIsSearchOpen(false)}
        movies={allMovies}
        shows={allShows}
        youtube={allYouTube}
        onPlay={handlePlayMpv}
        onOpenDetails={handleOpenDetails}
      />

      {/* Preferences & Server Connection Settings Modal */}
      <SettingsModal
        isOpen={isSettingsOpen}
        onClose={() => setIsSettingsOpen(false)}
        currentSession={session}
        onSessionUpdated={handleSessionUpdated}
        onOpenProfileSwitcher={() => {
          setIsSettingsOpen(false);
          setProfileSwitcherInitialView('profiles');
          setIsProfileSwitcherOpen(true);
        }}
        onOpenStartupWizard={() => {
          setIsSettingsOpen(false);
          setIsStartupWizardOpen(true);
        }}
      />

      {/* Profile Switcher & Jellyfin Users Modal */}
      <ProfileSwitcherModal
        isOpen={isProfileSwitcherOpen}
        onClose={() => setIsProfileSwitcherOpen(false)}
        session={session}
        serverUrl={session?.serverUrl || ''}
        onSelectProfile={handleProfileSwitched}
        onSignOut={handleSignOut}
        onOpenSettings={() => setIsSettingsOpen(true)}
        initialView={profileSwitcherInitialView}
        onOpenStartupWizard={() => {
          setIsProfileSwitcherOpen(false);
          setIsStartupWizardOpen(true);
        }}
      />

      {/* First-Time Startup Wizard Modal */}
      <StartupWizardModal
        isOpen={isStartupWizardOpen}
        onClose={() => setIsStartupWizardOpen(false)}
        onComplete={(newSession) => {
          setIsStartupWizardOpen(false);
          handleProfileSwitched(newSession);
        }}
        canClose={getSavedServers().length > 0}
      />

      {/* Jellyfin Server Dashboard Modal */}
      <ServerDashboardModal
        session={session}
        isOpen={isServerDashboardOpen}
        onClose={() => setIsServerDashboardOpen(false)}
      />

      {/* Global Edit Images Modal */}
      {session && mediaForEditImages && (
        <EditImagesModal
          media={mediaForEditImages}
          session={session}
          isOpen={!!mediaForEditImages}
          onClose={() => setMediaForEditImages(null)}
          onImageUpdated={handleGlobalImageUpdated}
        />
      )}
      </div>
    </MediaContextMenuProvider>
  );
};

export default App;
