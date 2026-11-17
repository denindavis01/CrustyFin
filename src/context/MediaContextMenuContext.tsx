import React, { createContext, useContext, useState, useEffect, useRef, useCallback } from 'react';
import { Image as ImageIcon, Info, RotateCw, Copy, CheckCircle2 } from 'lucide-react';
import { MediaItem } from '../types/media';
import {
  JellyfinSession,
  buildStreamUrl,
  refreshItemMetadata,
  fetchItemDetails,
} from '../services/jellyfinApi';
import { EditImagesModal } from '../components/EditImagesModal';
import { MediaInfoModal } from '../components/MediaInfoModal';

export type ContextMediaTarget = (Partial<MediaItem> & {
  id: string;
  name?: string;
  [key: string]: any;
});

interface ContextMenuState {
  isOpen: boolean;
  position: { x: number; y: number };
  media: ContextMediaTarget | null;
}

interface MediaContextMenuContextType {
  openContextMenu: (media: ContextMediaTarget, e: React.MouseEvent | MouseEvent) => void;
  closeContextMenu: () => void;
}

const MediaContextMenuContext = createContext<MediaContextMenuContextType>({
  openContextMenu: () => {},
  closeContextMenu: () => {},
});

export const useMediaContextMenu = () => useContext(MediaContextMenuContext);

interface MediaContextMenuProviderProps {
  children: React.ReactNode;
  session: JellyfinSession | null;
  onRefreshItem?: (itemId: string) => void;
}

export const MediaContextMenuProvider: React.FC<MediaContextMenuProviderProps> = ({
  children,
  session,
  onRefreshItem,
}) => {
  const [contextMenu, setContextMenu] = useState<ContextMenuState>({
    isOpen: false,
    position: { x: 0, y: 0 },
    media: null,
  });

  // Modal targets
  const [mediaForEditImages, setMediaForEditImages] = useState<any | null>(null);
  const [mediaForInfo, setMediaForInfo] = useState<MediaItem | null>(null);

  // Toast feedback
  const [toastMessage, setToastMessage] = useState<string | null>(null);
  const [isRefreshing, setIsRefreshing] = useState(false);

  const menuRef = useRef<HTMLDivElement>(null);

  const showToast = useCallback((msg: string, durationMs = 2500) => {
    setToastMessage(msg);
    setTimeout(() => {
      setToastMessage((cur) => (cur === msg ? null : cur));
    }, durationMs);
  }, []);

  const closeContextMenu = useCallback(() => {
    setContextMenu((prev) => ({ ...prev, isOpen: false }));
  }, []);

  const openContextMenu = useCallback((media: ContextMediaTarget, e: React.MouseEvent | MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();

    const menuWidth = 200;
    const menuHeight = 180;
    const padding = 12;

    const posX = Math.max(padding, Math.min(e.clientX, window.innerWidth - menuWidth - padding));
    const posY = Math.max(padding, Math.min(e.clientY, window.innerHeight - menuHeight - padding));

    setContextMenu({
      isOpen: true,
      position: { x: posX, y: posY },
      media,
    });
  }, []);

  // Close context menu on outside click or scroll or Esc
  useEffect(() => {
    if (!contextMenu.isOpen) return;

    const handleClickOutside = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        closeContextMenu();
      }
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        closeContextMenu();
      }
    };

    document.addEventListener('mousedown', handleClickOutside);
    window.addEventListener('keydown', handleKeyDown);

    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [contextMenu.isOpen, closeContextMenu]);

  // Action: Edit images
  const handleEditImages = () => {
    if (!contextMenu.media) return;
    const target = contextMenu.media;
    closeContextMenu();

    setMediaForEditImages({
      id: target.id,
      title: (target as any).title || (target as any).name || 'Untitled',
      year: target.year,
      mediaType: target.mediaType,
      posterUrl: target.posterUrl,
      backdropUrl: target.backdropUrl,
    });
  };

  // Action: Media Info
  const handleMediaInfo = async () => {
    if (!contextMenu.media) return;
    const target = contextMenu.media;
    closeContextMenu();

    // If media already has full sources/streams, use directly
    if (target.mediaSources && target.mediaSources.length > 0) {
      setMediaForInfo(target as MediaItem);
      return;
    }

    // Set immediate partial info so modal appears immediately
    setMediaForInfo(target as MediaItem);

    // Fetch full details in background to populate tracks, bitrate, codec, path, container
    if (session) {
      try {
        const full = await fetchItemDetails(session, target.id);
        setMediaForInfo(full);
      } catch (err) {
        console.warn('Could not load detailed media info for modal:', err);
      }
    }
  };

  // Action: Refresh metadata
  const handleRefreshMetadata = async () => {
    if (!contextMenu.media || !session || isRefreshing) return;
    const target = contextMenu.media;
    const itemTitle = (target as any).title || (target as any).name || 'Title';
    closeContextMenu();

    setIsRefreshing(true);
    showToast(`Refreshing metadata for ${itemTitle}...`, 4000);

    try {
      const ok = await refreshItemMetadata(session, target.id);
      if (ok) {
        showToast(`Metadata refreshed for ${itemTitle}`);
        onRefreshItem?.(target.id);
      } else {
        showToast(`Failed to refresh metadata`);
      }
    } catch {
      showToast(`Error refreshing metadata`);
    } finally {
      setIsRefreshing(false);
    }
  };

  // Action: Copy Stream URL
  const handleCopyStreamUrl = async () => {
    if (!contextMenu.media) return;
    const target = contextMenu.media;
    closeContextMenu();

    const url = target.streamUrl || (session ? buildStreamUrl(session, target.id) : '');
    if (!url) {
      showToast('No stream URL available');
      return;
    }

    try {
      await navigator.clipboard.writeText(url);
      showToast('Stream URL copied to clipboard');
    } catch {
      showToast('Failed to copy stream URL');
    }
  };

  return (
    <MediaContextMenuContext.Provider value={{ openContextMenu, closeContextMenu }}>
      {children}

      {/* Floating Right-Click Context Menu Popup */}
      {contextMenu.isOpen && contextMenu.media && (
        <div
          ref={menuRef}
          style={{ top: contextMenu.position.y, left: contextMenu.position.x }}
          className="fixed z-[9999] min-w-[195px] max-w-[240px] bg-[#141416]/95 backdrop-blur-2xl border border-white/10 rounded-2xl p-1.5 shadow-2xl animate-in fade-in zoom-in-95 duration-100 select-none text-white text-left font-sans"
          onClick={(e) => e.stopPropagation()}
          onContextMenu={(e) => e.preventDefault()}
        >
          {/* Edit images */}
          <button
            type="button"
            onClick={handleEditImages}
            className="w-full flex items-center gap-3 px-3.5 py-2.5 rounded-xl text-xs sm:text-[13px] font-semibold text-zinc-200 hover:text-white hover:bg-white/10 active:bg-white/15 transition-colors cursor-pointer group text-left"
          >
            <ImageIcon className="w-4 h-4 text-zinc-300 group-hover:text-white shrink-0 stroke-[2.2]" />
            <span>Edit images</span>
          </button>

          {/* Media Info */}
          <button
            type="button"
            onClick={handleMediaInfo}
            className="w-full flex items-center gap-3 px-3.5 py-2.5 rounded-xl text-xs sm:text-[13px] font-semibold text-zinc-200 hover:text-white hover:bg-white/10 active:bg-white/15 transition-colors cursor-pointer group text-left"
          >
            <Info className="w-4 h-4 text-zinc-300 group-hover:text-white shrink-0 stroke-[2.2]" />
            <span>Media Info</span>
          </button>

          {/* Refresh metadata */}
          <button
            type="button"
            onClick={handleRefreshMetadata}
            className="w-full flex items-center gap-3 px-3.5 py-2.5 rounded-xl text-xs sm:text-[13px] font-semibold text-zinc-200 hover:text-white hover:bg-white/10 active:bg-white/15 transition-colors cursor-pointer group text-left"
          >
            <RotateCw
              className={`w-4 h-4 text-zinc-300 group-hover:text-white shrink-0 stroke-[2.2] ${
                isRefreshing ? 'animate-spin text-emerald-400' : ''
              }`}
            />
            <span>Refresh metadata</span>
          </button>

          {/* Copy Stream URL */}
          <button
            type="button"
            onClick={handleCopyStreamUrl}
            className="w-full flex items-center gap-3 px-3.5 py-2.5 rounded-xl text-xs sm:text-[13px] font-semibold text-zinc-200 hover:text-white hover:bg-white/10 active:bg-white/15 transition-colors cursor-pointer group text-left"
          >
            <Copy className="w-4 h-4 text-zinc-300 group-hover:text-white shrink-0 stroke-[2.2]" />
            <span>Copy Stream URL</span>
          </button>
        </div>
      )}

      {/* Global Edit Images Modal */}
      {session && mediaForEditImages && (
        <EditImagesModal
          media={mediaForEditImages}
          session={session}
          isOpen={!!mediaForEditImages}
          onClose={() => setMediaForEditImages(null)}
          onImageUpdated={() => {
            if (mediaForEditImages.id) {
              onRefreshItem?.(mediaForEditImages.id);
            }
          }}
        />
      )}

      {/* Global Media Info Modal */}
      {mediaForInfo && (
        <MediaInfoModal
          media={mediaForInfo}
          isOpen={!!mediaForInfo}
          onClose={() => setMediaForInfo(null)}
        />
      )}

      {/* Context Menu Toast Feedback */}
      {toastMessage && (
        <div className="fixed bottom-6 right-6 z-[10000] flex items-center gap-2.5 px-4 py-2.5 rounded-xl bg-[#17171A] border border-white/20 text-white font-mono text-xs shadow-2xl animate-in fade-in slide-in-from-bottom-2 duration-200">
          <CheckCircle2 className="w-4 h-4 text-white shrink-0" />
          <span>{toastMessage}</span>
        </div>
      )}
    </MediaContextMenuContext.Provider>
  );
};
