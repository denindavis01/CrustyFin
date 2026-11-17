import React from 'react';
import { Film, Tv, Home, Search, Music, ListVideo, Wifi, LogIn, Video, Settings, Users, Server, ArrowLeft } from 'lucide-react';
import { LibraryView } from '../types/media';
import { JellyfinSession, getUserAvatarUrl } from '../services/jellyfinApi';

interface PlayerTopNavProps {
  views: LibraryView[];
  selectedViewId: string;
  onSelectView: (viewId: string, collectionType?: string) => void;
  activeNavId: string;
  onSelectNav: (id: string) => void;
  session: JellyfinSession | null;
  onOpenSettings: () => void;
  onOpenProfileSwitcher?: () => void;
  onOpenServerSwitcher?: () => void;
  onOpenSearch?: () => void;
  onOpenServerDashboard?: () => void;
  controllerConnected?: boolean;
  onBack?: () => void;
}

export const PlayerTopNav: React.FC<PlayerTopNavProps> = ({
  views,
  selectedViewId,
  onSelectView,
  activeNavId,
  onSelectNav,
  session,
  onOpenSettings,
  onOpenProfileSwitcher,
  onOpenServerSwitcher,
  onOpenSearch,
  onOpenServerDashboard,
  controllerConnected,
  onBack,
}) => {
  const getLibraryIcon = (v: LibraryView) => {
    const name = v.name.toLowerCase();
    if (name.includes('youtube')) return Video;
    if (name.includes('music') || v.collectionType === 'music') return Music;
    if (v.collectionType === 'tvshows' || name.includes('show')) return Tv;
    if (v.collectionType === 'movies') return Film;
    if (v.collectionType === 'playlists') return ListVideo;
    return Video;
  };

  return (
    <header className="relative z-30 flex items-center justify-between py-2 w-full select-none gap-4">
      {/* Dynamic User Libraries */}
      <div className="flex items-center gap-2 overflow-x-auto py-1 no-scrollbar flex-1">
        {/* Back Button when viewing Media Details */}
        {onBack && (
          <button
            onClick={onBack}
            className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-full text-xs font-bold tracking-wide whitespace-nowrap transition-all duration-150 shrink-0 bg-white/10 hover:bg-white text-white hover:text-black border border-white/20 hover:border-white shadow-md active:scale-95 cursor-pointer group"
            title="Go back (Esc)"
          >
            <ArrowLeft className="w-3.5 h-3.5 transition-transform group-hover:-translate-x-0.5" />
            <span>Back</span>
          </button>
        )}

        {/* Home */}
        <button
          onClick={() => {
            onSelectView('all', undefined);
            onSelectNav('nav-all');
          }}
          className={`flex items-center gap-2 px-3.5 py-1.5 rounded-full text-xs font-semibold tracking-wide whitespace-nowrap transition-all duration-150 shrink-0 ${
            selectedViewId === 'all' && !onBack
              ? 'bg-white text-black font-extrabold shadow-md'
              : 'bg-[#17171A] border border-white/10 text-zinc-300 hover:text-white hover:border-white/30'
          }`}
        >
          <Home className="w-3.5 h-3.5" />
          <span>Home</span>
        </button>

        {/* Dynamic Jellyfin Views */}
        {views.map((v) => {
          const Icon = getLibraryIcon(v);
          const isSelected = selectedViewId === v.id;
          const isYouTube = v.name.toLowerCase().includes('youtube');
          const targetCollectionType = isYouTube ? 'youtube' : v.collectionType;
          return (
            <button
              key={v.id}
              onClick={() => {
                onSelectView(v.id, targetCollectionType);
                onSelectNav(`nav-${v.id}`);
              }}
              className={`flex items-center gap-2 px-3.5 py-1.5 rounded-full text-xs font-semibold tracking-wide whitespace-nowrap transition-all duration-150 shrink-0 ${
                isSelected
                  ? 'bg-white text-black font-extrabold shadow-md'
                  : 'bg-[#17171A] border border-white/10 text-zinc-300 hover:text-white hover:border-white/30'
              }`}
            >
              <Icon className="w-3.5 h-3.5 text-zinc-400" />
              <span>{v.name}</span>
            </button>
          );
        })}
      </div>

      {/* Right Controls: Search & User Settings */}
      <div className="flex items-center gap-1.5 sm:gap-2.5 shrink-0">
        {/* Quick Search Button */}
        {onOpenSearch && (
          <button
            onClick={onOpenSearch}
            className="flex items-center gap-2 p-2 sm:px-3.5 sm:py-1.5 rounded-full border border-white/10 bg-[#17171A] hover:bg-[#202024] text-xs text-zinc-300 hover:text-white hover:border-white/30 transition-all shadow-sm active:scale-95"
            title="Search library (Ctrl+K)"
          >
            <Search className="w-3.5 h-3.5 text-zinc-400" />
            <span className="hidden sm:inline font-medium">Search</span>
            <kbd className="hidden md:inline-block px-1.5 py-0.2 rounded bg-white/5 text-[10px] font-mono text-zinc-400 border border-white/10">
              Ctrl+K
            </kbd>
          </button>
        )}

        {/* Server Dashboard Button */}
        {session && onOpenServerDashboard && (
          <button
            onClick={onOpenServerDashboard}
            className="flex items-center gap-2 p-2 sm:px-3 sm:py-1.5 rounded-full border border-white/10 bg-[#17171A] hover:bg-[#202024] text-xs text-zinc-300 hover:text-white hover:border-white/30 transition-all shadow-sm active:scale-95 cursor-pointer"
            title="Open Server Dashboard (Live Sessions, Tasks, Activity)"
          >
            <Server className="w-3.5 h-3.5 text-emerald-400" />
            <span className="hidden md:inline font-semibold">Dashboard</span>
            <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
          </button>
        )}

        {controllerConnected && (
          <div className="hidden lg:flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-zinc-800 border border-white/10 text-zinc-300 text-[10px] font-bold uppercase tracking-wider">
            <span className="w-1.5 h-1.5 rounded-full bg-white" />
            Gamepad
          </div>
        )}

        {/* Server Connection & Switcher Button */}
        <button
          onClick={onOpenServerSwitcher || onOpenProfileSwitcher}
          className="hidden md:flex items-center gap-2 px-3 py-1.5 rounded-full border border-white/10 bg-[#17171A] hover:bg-[#202024] hover:border-white/30 text-xs text-zinc-300 hover:text-white transition-all shadow-sm active:scale-95 cursor-pointer group"
          title={
            session
              ? `Connected to ${session.serverName || 'Jellyfin'} (${session.serverUrl}) • Click to manage servers`
              : 'Click to manage servers'
          }
        >
          <Server className="w-3.5 h-3.5 text-zinc-400 group-hover:text-white" />
          <span className="hidden sm:inline font-semibold text-white max-w-[150px] truncate">
            {session?.serverName ||
              (session?.serverUrl
                ? session.serverUrl.replace(/^https?:\/\//i, '').replace(/:\d+.*$/, '').replace(/\/.*$/, '')
                : 'Jellyfin')}
          </span>
          <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
        </button>

        {/* User Profile Button */}
        <button
          onClick={onOpenProfileSwitcher || onOpenSettings}
          className="flex items-center gap-2 px-2 sm:pl-3 sm:pr-2 py-1.5 rounded-full bg-[#17171A] border border-white/10 hover:border-white/30 hover:bg-[#202024] transition-all duration-150 shadow-md group active:scale-95 cursor-pointer"
          title={session ? `Signed in as ${session.username} • Click to switch profiles` : 'Click to select profile'}
        >
          <span className="hidden sm:inline text-xs font-bold text-white tracking-tight group-hover:text-zinc-200">
            {session ? session.username : 'Profiles'}
          </span>

          <div className="relative">
            {session ? (
              <div className="w-7 h-7 rounded-full overflow-hidden bg-zinc-800 border border-white/20 shadow-md group-hover:border-white group-hover:scale-105 transition-all flex items-center justify-center relative">
                {/* Fallback Monogram initials underneath */}
                <div className="absolute inset-0 flex items-center justify-center bg-zinc-800 text-white font-black text-[11px] select-none">
                  {session.username.slice(0, 2).toUpperCase()}
                </div>
                {/* Real Jellyfin Avatar Picture on top */}
                <img
                  src={getUserAvatarUrl(session.serverUrl, session.userId, session.primaryImageTag, session.token)}
                  alt={session.username}
                  className="absolute inset-0 w-full h-full object-cover"
                  onError={(e) => {
                    (e.target as HTMLImageElement).style.display = 'none';
                  }}
                />
              </div>
            ) : (
              <div className="w-7 h-7 rounded-full bg-zinc-700 text-zinc-300 flex items-center justify-center">
                <Users className="w-3.5 h-3.5" />
              </div>
            )}
            <span className="absolute -top-0.5 -right-0.5 w-2.5 h-2.5 rounded-full bg-emerald-400 ring-2 ring-[#17171A]" />
          </div>
        </button>

        {/* Quick Settings Gear Button */}
        <button
          onClick={onOpenSettings}
          className="w-8 h-8 rounded-full bg-[#17171A] hover:bg-[#202024] border border-white/10 hover:border-white/30 text-zinc-400 hover:text-white flex items-center justify-center transition-all shadow-sm active:scale-95 cursor-pointer"
          title="Open Settings & Preferences"
          aria-label="Settings"
        >
          <Settings className="w-3.5 h-3.5 hover:rotate-45 transition-transform duration-300" />
        </button>
      </div>
    </header>
  );
};
