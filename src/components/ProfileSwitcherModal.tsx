import React, { useState, useEffect } from 'react';
import {
  X,
  User as UserIcon,
  Check,
  Lock,
  Loader2,
  Settings,
  LogOut,
  ChevronLeft,
  KeyRound,
  Sparkles,
  Server,
  Plus,
  Trash2,
  Edit3,
  Wifi,
  AlertCircle,
  RefreshCw,
  LogIn,
} from 'lucide-react';
import {
  JellyfinSession,
  JellyfinPublicUser,
  JellyfinServer,
  fetchPublicUsers,
  authenticateJellyfin,
  saveSession,
  getSavedSessionsForServer,
  getUserAvatarUrl,
  validateSessionToken,
  removeSavedSession,
  getSavedServers,
  saveServer,
  removeServer,
  updateServer,
  checkServerStatus,
  normalizeServerUrl,
} from '../services/jellyfinApi';

interface ProfileSwitcherModalProps {
  isOpen: boolean;
  onClose: () => void;
  session: JellyfinSession | null;
  serverUrl: string;
  onSelectProfile: (newSession: JellyfinSession) => void;
  onSignOut: () => void;
  onOpenSettings: () => void;
  initialView?: 'profiles' | 'servers';
  onOpenStartupWizard?: () => void;
}

type ModalView = 'profiles' | 'servers' | 'password' | 'manual_login' | 'add_server' | 'edit_server';

export const ProfileSwitcherModal: React.FC<ProfileSwitcherModalProps> = ({
  isOpen,
  onClose,
  session,
  serverUrl,
  onSelectProfile,
  onSignOut,
  onOpenSettings,
  initialView = 'profiles',
  onOpenStartupWizard,
}) => {
  const [view, setView] = useState<ModalView>(initialView);
  const [servers, setServers] = useState<JellyfinServer[]>(getSavedServers);
  const [selectedServerUrl, setSelectedServerUrl] = useState<string>(
    normalizeServerUrl(serverUrl || session?.serverUrl || '')
  );

  // Profiles on selected server
  const [users, setUsers] = useState<JellyfinPublicUser[]>([]);
  const [isLoadingUsers, setIsLoadingUsers] = useState<boolean>(false);
  const [userFetchError, setUserFetchError] = useState<string | null>(null);

  // Authentication states
  const [selectedUserForPassword, setSelectedUserForPassword] = useState<JellyfinPublicUser | null>(null);
  const [password, setPassword] = useState<string>('');
  const [manualUsername, setManualUsername] = useState<string>('');
  const [manualPassword, setManualPassword] = useState<string>('');
  const [authError, setAuthError] = useState<string | null>(null);
  const [isSubmitting, setIsSubmitting] = useState<boolean>(false);

  // Server management states
  const [serverStatusMap, setServerStatusMap] = useState<
    Record<string, { online: boolean; pingMs?: number; version?: string; checking?: boolean }>
  >({});
  const [newServerAddress, setNewServerAddress] = useState<string>('');
  const [newServerName, setNewServerName] = useState<string>('');
  const [isTestingNewServer, setIsTestingNewServer] = useState<boolean>(false);
  const [newServerTestResult, setNewServerTestResult] = useState<{
    success: boolean;
    message: string;
    serverName?: string;
    version?: string;
  } | null>(null);
  const [editingServer, setEditingServer] = useState<JellyfinServer | null>(null);
  const [editServerName, setEditServerName] = useState<string>('');
  const [editServerUrl, setEditServerUrl] = useState<string>('');
  const [confirmDeleteServerId, setConfirmDeleteServerId] = useState<string | null>(null);

  // Sync servers and initial view when modal opens
  useEffect(() => {
    if (isOpen) {
      const saved = getSavedServers();
      setServers(saved);
      const activeUrl = normalizeServerUrl(session?.serverUrl || serverUrl || saved[0]?.url || '');
      setSelectedServerUrl(activeUrl);
      if (saved.length === 0) {
        if (onOpenStartupWizard) {
          onClose();
          onOpenStartupWizard();
          return;
        }
        setView('add_server');
      } else {
        setView(initialView);
      }
      setSelectedUserForPassword(null);
      setPassword('');
      setAuthError(null);
      setNewServerTestResult(null);
      setConfirmDeleteServerId(null);
    }
  }, [isOpen, initialView, session?.serverUrl, serverUrl, onOpenStartupWizard, onClose]);

  // Load public users for the currently selected server
  useEffect(() => {
    if (!isOpen || (view !== 'profiles' && view !== 'password')) return;
    if (!selectedServerUrl) return;

    setIsLoadingUsers(true);
    setUserFetchError(null);

    fetchPublicUsers(selectedServerUrl)
      .then((publicUsers) => {
        setUsers(publicUsers);
      })
      .catch((err) => {
        console.warn('Could not fetch users for server:', selectedServerUrl, err);
        setUserFetchError(`Could not reach server at ${selectedServerUrl}. Verify URL or connection.`);
        setUsers([]);
      })
      .finally(() => {
        setIsLoadingUsers(false);
      });
  }, [isOpen, selectedServerUrl, view]);

  // Live ping check for servers when on 'servers' view
  useEffect(() => {
    if (!isOpen || view !== 'servers') return;

    servers.forEach((srv) => {
      setServerStatusMap((prev) => ({
        ...prev,
        [srv.url]: { ...prev[srv.url], checking: true, online: prev[srv.url]?.online ?? true },
      }));

      checkServerStatus(srv.url).then((res) => {
        setServerStatusMap((prev) => ({
          ...prev,
          [srv.url]: {
            checking: false,
            online: res.online,
            pingMs: res.pingMs,
            version: res.version,
          },
        }));
      });
    });
  }, [isOpen, view, servers]);

  // Keyboard navigation & ESC handling
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && isOpen) {
        if (view === 'password' || view === 'manual_login') {
          setView('profiles');
          setSelectedUserForPassword(null);
          setPassword('');
          setAuthError(null);
        } else if (view === 'add_server' || view === 'edit_server') {
          setView('servers');
          setNewServerTestResult(null);
        } else if (view === 'servers' && initialView !== 'servers') {
          setView('profiles');
        } else {
          onClose();
        }
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, view, initialView, onClose]);

  if (!isOpen) return null;

  const savedSessionsForSelectedServer = getSavedSessionsForServer(selectedServerUrl);
  const activeAuthToken =
    session?.serverUrl === selectedServerUrl ? session.token : Object.values(savedSessionsForSelectedServer)[0]?.token;

  const currentSelectedServerObj =
    servers.find((s) => normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(selectedServerUrl).toLowerCase()) || {
      id: 'custom',
      name:
        normalizeServerUrl(selectedServerUrl).toLowerCase() === normalizeServerUrl(session?.serverUrl || '').toLowerCase()
          ? session?.serverName || 'Jellyfin Server'
          : 'Jellyfin Server',
      url: selectedServerUrl,
    };

  // Switch selected server tab and immediately connect if profile exists
  const handleSelectServer = async (srv: JellyfinServer, targetUsername?: string) => {
    const cleanUrl = normalizeServerUrl(srv.url);
    setSelectedServerUrl(cleanUrl);
    setSelectedUserForPassword(null);
    setPassword('');
    setAuthError(null);

    // Look for saved authenticated sessions for this server
    const srvSessions = getSavedSessionsForServer(cleanUrl);
    const candidateUsername = targetUsername || session?.username;

    let candidateSession: JellyfinSession | undefined;
    if (candidateUsername) {
      candidateSession =
        srvSessions[candidateUsername.toLowerCase()] ||
        Object.values(srvSessions).find(
          (s) => s.username?.toLowerCase() === candidateUsername.toLowerCase()
        );
    }

    if (!candidateSession) {
      // If no session matches candidateUsername, see if there's any saved session on this server
      candidateSession = Object.values(srvSessions)[0];
    }

    // If an authenticated session is saved for this server, automatically connect to it!
    if (candidateSession && candidateSession.token) {
      setIsSubmitting(true);
      try {
        const isValid = await validateSessionToken(cleanUrl, candidateSession.token);
        if (isValid) {
          const switchedSession: JellyfinSession = {
            ...candidateSession,
            serverUrl: cleanUrl,
            serverName: srv.name || candidateSession.serverName || 'Jellyfin Server',
          };
          saveSession(switchedSession);
          onSelectProfile(switchedSession);
          onClose();
          return;
        } else {
          // Token expired on server, remove it
          if (candidateSession.userId) removeSavedSession(candidateSession.userId, cleanUrl);
          if (candidateSession.username) removeSavedSession(candidateSession.username, cleanUrl);
        }
      } catch (err) {
        console.warn('Could not validate session for server:', cleanUrl, err);
      } finally {
        setIsSubmitting(false);
      }
    }

    // If no saved session (or token expired), switch to profiles view so user can choose or log in
    setView('profiles');
  };

  // Handle clicking a profile card
  const handleProfileClick = async (user: JellyfinPublicUser) => {
    const isCurrentActive =
      session &&
      normalizeServerUrl(session.serverUrl).toLowerCase() === selectedServerUrl.toLowerCase() &&
      session.userId === user.id;

    if (isCurrentActive) {
      setIsSubmitting(true);
      const isValid = await validateSessionToken(selectedServerUrl, session.token);
      setIsSubmitting(false);
      if (isValid) {
        onSelectProfile(session);
        onClose();
        return;
      }
      removeSavedSession(user.id, selectedServerUrl);
      removeSavedSession(user.name, selectedServerUrl);
      setSelectedUserForPassword(user);
      setView('password');
      setPassword('');
      setAuthError(`Session expired for ${user.name}. Please enter your password.`);
      return;
    }

    // Check for saved authenticated session on this server
    const saved = savedSessionsForSelectedServer[user.id] || savedSessionsForSelectedServer[user.name.toLowerCase()];
    if (saved && saved.token) {
      setIsSubmitting(true);
      const isValid = await validateSessionToken(selectedServerUrl, saved.token);
      setIsSubmitting(false);
      if (isValid) {
        const matchedServer = servers.find(
          (s) => normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(selectedServerUrl).toLowerCase()
        );
        const resolvedServerName = matchedServer?.name || currentSelectedServerObj.name || 'Jellyfin Server';
        const switchedSession: JellyfinSession = {
          ...saved,
          serverUrl: selectedServerUrl,
          serverName: resolvedServerName,
          primaryImageTag: user.primaryImageTag || saved.primaryImageTag,
        };
        saveSession(switchedSession);
        onSelectProfile(switchedSession);
        onClose();
        return;
      } else {
        removeSavedSession(user.id, selectedServerUrl);
        removeSavedSession(user.name, selectedServerUrl);
        setSelectedUserForPassword(user);
        setView('password');
        setPassword('');
        setAuthError(`Saved session for ${user.name} has expired. Please enter your password.`);
        return;
      }
    }

    // Direct passwordless login if user has no password
    if (user.hasPassword === false) {
      setIsSubmitting(true);
      setAuthError(null);
      try {
        const newSession = await authenticateJellyfin(selectedServerUrl, user.name, '');
        const matchedServer = servers.find(
          (s) => normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(selectedServerUrl).toLowerCase()
        );
        newSession.serverName = matchedServer?.name || currentSelectedServerObj.name || 'Jellyfin Server';
        saveSession(newSession);
        onSelectProfile(newSession);
        onClose();
      } catch {
        setSelectedUserForPassword(user);
        setView('password');
        setPassword('');
      } finally {
        setIsSubmitting(false);
      }
      return;
    }

    // Prompt for password
    setSelectedUserForPassword(user);
    setView('password');
    setPassword('');
    setAuthError(null);
  };

  // Submit password for chosen profile
  const handlePasswordSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedUserForPassword) return;

    setIsSubmitting(true);
    setAuthError(null);
    try {
      const newSession = await authenticateJellyfin(
        selectedServerUrl,
        selectedUserForPassword.name,
        password
      );
      const matchedServer = servers.find(
        (s) => normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(selectedServerUrl).toLowerCase()
      );
      newSession.serverName = matchedServer?.name || currentSelectedServerObj.name || 'Jellyfin Server';
      saveSession(newSession);
      onSelectProfile(newSession);
      onClose();
    } catch (err: any) {
      setAuthError(err.message || 'Incorrect password. Please try again.');
    } finally {
      setIsSubmitting(false);
    }
  };

  // Submit manual login (for hidden/unlisted users)
  const handleManualLoginSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!manualUsername.trim()) {
      setAuthError('Please enter a username.');
      return;
    }

    setIsSubmitting(true);
    setAuthError(null);
    try {
      const newSession = await authenticateJellyfin(
        selectedServerUrl,
        manualUsername.trim(),
        manualPassword
      );
      const matchedServer = servers.find(
        (s) => normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(selectedServerUrl).toLowerCase()
      );
      newSession.serverName = matchedServer?.name || currentSelectedServerObj.name || 'Jellyfin Server';
      saveSession(newSession);
      onSelectProfile(newSession);
      onClose();
    } catch (err: any) {
      setAuthError(err.message || 'Login failed. Check your username and password.');
    } finally {
      setIsSubmitting(false);
    }
  };

  // Forget a saved user's credentials on this server
  const handleForgetProfile = (userId: string, userName: string, e: React.MouseEvent) => {
    e.stopPropagation();
    removeSavedSession(userId, selectedServerUrl);
    removeSavedSession(userName, selectedServerUrl);
    setServers(getSavedServers());
  };

  // Test connection to new server
  const handleTestNewServer = async () => {
    const clean = normalizeServerUrl(newServerAddress);
    if (!clean) {
      setNewServerTestResult({ success: false, message: 'Please enter a valid server address.' });
      return;
    }
    setIsTestingNewServer(true);
    setNewServerTestResult(null);

    const res = await checkServerStatus(clean);
    setIsTestingNewServer(false);

    if (res.online) {
      setNewServerTestResult({
        success: true,
        message: `Reachable! ${res.serverName || 'Jellyfin'} (v${res.version || '10.x'}) • ${res.pingMs}ms`,
        serverName: res.serverName,
        version: res.version,
      });
      if (!newServerName && res.serverName) {
        setNewServerName(res.serverName);
      }
    } else {
      setNewServerTestResult({
        success: false,
        message: res.error || 'Could not reach server. Verify IP, port, and network.',
      });
    }
  };

  // Add and save new server
  const handleSaveNewServer = (connectNow: boolean) => {
    const clean = normalizeServerUrl(newServerAddress);
    if (!clean) return;

    const srv: JellyfinServer = {
      id: `srv-${Date.now()}`,
      name: newServerName.trim() || newServerTestResult?.serverName || 'Jellyfin Server',
      url: clean,
      version: newServerTestResult?.version,
      lastConnected: new Date().toISOString(),
    };

    saveServer(srv);
    const updated = getSavedServers();
    setServers(updated);
    setNewServerAddress('');
    setNewServerName('');
    setNewServerTestResult(null);

    if (connectNow) {
      setSelectedServerUrl(clean);
      setView('profiles');
    } else {
      setView('servers');
    }
  };

  // Save edited server
  const handleSaveEditServer = () => {
    if (!editingServer) return;
    const clean = normalizeServerUrl(editServerUrl);
    if (!clean) return;

    updateServer(editingServer.id, {
      name: editServerName.trim() || editingServer.name,
      url: clean,
    });

    const updated = getSavedServers();
    setServers(updated);
    if (normalizeServerUrl(selectedServerUrl).toLowerCase() === normalizeServerUrl(editingServer.url).toLowerCase()) {
      setSelectedServerUrl(clean);
    }
    setEditingServer(null);
    setView('servers');
  };

  // Delete server
  const handleDeleteServer = (srv: JellyfinServer) => {
    removeServer(srv.id);
    const updated = getSavedServers();
    setServers(updated);
    setConfirmDeleteServerId(null);

    if (session && normalizeServerUrl(session.serverUrl).toLowerCase() === normalizeServerUrl(srv.url).toLowerCase()) {
      onSignOut();
    }

    if (normalizeServerUrl(selectedServerUrl).toLowerCase() === normalizeServerUrl(srv.url).toLowerCase()) {
      const nextServer = updated[0];
      if (nextServer) {
        setSelectedServerUrl(normalizeServerUrl(nextServer.url));
      } else {
        setSelectedServerUrl('');
      }
    }
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/85 backdrop-blur-md animate-fade-in select-none"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="relative w-full max-w-3xl bg-[#121215] border border-white/10 rounded-[28px] p-6 sm:p-8 shadow-2xl flex flex-col overflow-hidden max-h-[90vh]"
      >
        {/* UNIFIED HEADER ROW - ALWAYS PERFECTLY SPACED, ZERO OVERLAP */}
        <div className="w-full flex items-center justify-between gap-3 pb-4 mb-4 border-b border-white/5 shrink-0">
          {/* Header Left Area */}
          {view === 'profiles' ? (
            <div className="flex items-center gap-2 overflow-x-auto no-scrollbar py-0.5 flex-1 min-w-0 pr-2">
              <span className="text-[11px] font-mono uppercase tracking-wider text-zinc-500 mr-1 flex items-center gap-1.5 shrink-0">
                <Server className="w-3.5 h-3.5 text-zinc-400" />
                <span>Server:</span>
              </span>

              {/* Server Pills */}
              {servers.map((srv) => {
                const isSelected = normalizeServerUrl(srv.url).toLowerCase() === selectedServerUrl.toLowerCase();
                const isCurrentPlayingServer =
                  session && normalizeServerUrl(session.serverUrl).toLowerCase() === normalizeServerUrl(srv.url).toLowerCase();
                const status = serverStatusMap[srv.url];

                return (
                  <button
                    key={srv.id}
                    onClick={() => {
                      if (!isCurrentPlayingServer) {
                        handleSelectServer(srv);
                      } else {
                        setSelectedServerUrl(normalizeServerUrl(srv.url));
                        setView('profiles');
                      }
                    }}
                    className={`flex items-center gap-2 px-3 py-1.5 rounded-full text-xs font-semibold tracking-tight transition-all duration-150 cursor-pointer shrink-0 border ${
                      isCurrentPlayingServer
                        ? 'bg-white text-black font-extrabold border-white shadow-md'
                        : isSelected
                        ? 'bg-white/20 text-white font-bold border-white/40'
                        : 'bg-white/5 hover:bg-white/10 text-zinc-300 hover:text-white border-white/10'
                    }`}
                    title={`${srv.name} (${srv.url})`}
                  >
                    <span
                      className={`w-2 h-2 rounded-full ${
                        status?.checking
                          ? 'bg-amber-400 animate-pulse'
                          : status?.online === false
                          ? 'bg-rose-500'
                          : isCurrentPlayingServer
                          ? 'bg-emerald-400'
                          : 'bg-zinc-400'
                      }`}
                    />
                    <span className="truncate max-w-[120px]">{srv.name}</span>
                    {isCurrentPlayingServer && (
                      <span
                        className={`text-[9px] uppercase px-1.5 py-0.2 rounded-full font-bold ${
                          isSelected ? 'bg-black/10 text-black' : 'bg-emerald-500/20 text-emerald-300'
                        }`}
                      >
                        Active
                      </span>
                    )}
                  </button>
                );
              })}

              {/* Add Server Pill */}
              <button
                onClick={() => {
                  setView('add_server');
                  setNewServerAddress('');
                  setNewServerName('');
                  setNewServerTestResult(null);
                }}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium text-zinc-400 hover:text-white bg-white/5 hover:bg-white/10 border border-dashed border-white/20 transition-all cursor-pointer shrink-0"
                title="Add a new Jellyfin server"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>Add Server</span>
              </button>
            </div>
          ) : view === 'servers' ? (
            <div className="flex items-center gap-3 flex-1 min-w-0">
              <div className="w-8 h-8 rounded-xl bg-white/5 border border-white/10 flex items-center justify-center text-white shrink-0">
                <Server className="w-4 h-4 text-emerald-400" />
              </div>
              <div className="min-w-0">
                <h3 className="text-base font-black text-white tracking-tight leading-tight">
                  Saved Jellyfin Servers
                </h3>
                <p className="text-[11px] text-zinc-400 leading-tight truncate">
                  Manage connections, ping latency, and profiles across servers
                </p>
              </div>
            </div>
          ) : (
            <button
              onClick={() => {
                if (view === 'add_server' || view === 'edit_server') {
                  setView('servers');
                } else {
                  setView('profiles');
                }
              }}
              className="flex items-center gap-1.5 text-xs font-semibold text-zinc-400 hover:text-white transition-colors cursor-pointer"
            >
              <ChevronLeft className="w-4 h-4" />
              <span>{view === 'add_server' || view === 'edit_server' ? 'Back to Servers' : 'Back to Profiles'}</span>
            </button>
          )}

          {/* Header Right Action Area */}
          <div className="flex items-center gap-2.5 shrink-0">
            {view === 'profiles' && (
              <button
                onClick={() => setView('servers')}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-semibold text-zinc-300 hover:text-white bg-white/5 hover:bg-white/10 border border-white/10 transition-colors cursor-pointer"
              >
                <Settings className="w-3.5 h-3.5 text-zinc-400" />
                <span className="hidden sm:inline">Manage Servers</span>
              </button>
            )}

            {view === 'servers' && (
              <>
                <button
                  onClick={() => {
                    setView('add_server');
                    setNewServerAddress('');
                    setNewServerName('');
                    setNewServerTestResult(null);
                  }}
                  className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-colors cursor-pointer shadow-sm"
                >
                  <Plus className="w-3.5 h-3.5 stroke-[3]" />
                  <span>Add Server</span>
                </button>
                {servers.length > 0 && (
                  <button
                    onClick={() => setView('profiles')}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-semibold text-zinc-300 hover:text-white bg-white/5 hover:bg-white/10 border border-white/10 transition-colors cursor-pointer"
                  >
                    <span>View Profiles</span>
                  </button>
                )}
              </>
            )}

            {/* Close Button - Always aligned, never overlapping */}
            <button
              onClick={onClose}
              className="w-8 h-8 rounded-full bg-white/5 hover:bg-white/15 text-zinc-400 hover:text-white flex items-center justify-center transition-colors cursor-pointer shrink-0"
              aria-label="Close"
              title="Close (Esc)"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* VIEW 1: PROFILES SELECTION ("WHO IS WATCHING?") */}
        {view === 'profiles' && (
          <div className="w-full flex flex-col items-center text-center">
            <div className="flex items-center gap-2 mb-1.5">
              <Sparkles className="w-4 h-4 text-white" />
              <span className="text-xs font-mono uppercase tracking-widest text-zinc-400">
                {currentSelectedServerObj.name}
              </span>
            </div>

            <h2 className="text-2xl sm:text-3xl font-black text-white tracking-tight mb-2">
              Who is watching?
            </h2>
            <p className="text-xs text-zinc-400 max-w-md mb-6">
              Select your profile on <strong className="text-zinc-200">{currentSelectedServerObj.name}</strong> to load your personal watch progress and libraries
            </p>

            {isLoadingUsers ? (
              <div className="py-16 flex flex-col items-center justify-center gap-3">
                <Loader2 className="w-8 h-8 animate-spin text-white" />
                <span className="text-xs font-mono text-zinc-400">Loading profiles from {currentSelectedServerObj.name}...</span>
              </div>
            ) : userFetchError ? (
              <div className="py-10 px-4 flex flex-col items-center text-center max-w-md gap-3 bg-rose-500/10 border border-rose-500/20 rounded-2xl mb-6">
                <AlertCircle className="w-7 h-7 text-rose-400" />
                <div className="text-xs text-rose-200 font-medium">{userFetchError}</div>
                <div className="flex items-center gap-2 mt-2">
                  <button
                    onClick={() => {
                      setIsLoadingUsers(true);
                      setUserFetchError(null);
                      fetchPublicUsers(selectedServerUrl)
                        .then((u) => setUsers(u))
                        .catch((e) => setUserFetchError(e.message))
                        .finally(() => setIsLoadingUsers(false));
                    }}
                    className="px-4 py-1.5 rounded-full bg-white/10 hover:bg-white/20 text-white text-xs font-bold flex items-center gap-1.5 transition-colors cursor-pointer"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    <span>Retry</span>
                  </button>
                  <button
                    onClick={() => setView('manual_login')}
                    className="px-4 py-1.5 rounded-full bg-white text-black text-xs font-bold flex items-center gap-1.5 transition-colors cursor-pointer"
                  >
                    <LogIn className="w-3.5 h-3.5" />
                    <span>Manual Sign In</span>
                  </button>
                </div>
              </div>
            ) : users.length === 0 ? (
              <div className="py-12 flex flex-col items-center text-zinc-400 text-xs gap-3">
                <span>No public profiles found on {currentSelectedServerObj.name}.</span>
                <button
                  onClick={() => setView('manual_login')}
                  className="px-4 py-2 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all cursor-pointer flex items-center gap-2"
                >
                  <LogIn className="w-3.5 h-3.5" />
                  <span>Sign In with Username & Password</span>
                </button>
              </div>
            ) : (
              <div className="w-full grid grid-cols-2 sm:grid-cols-4 gap-6 sm:gap-8 justify-items-center mb-6 max-h-[46vh] overflow-y-auto no-scrollbar p-2">
                {users.map((user) => {
                  const isActive =
                    session &&
                    normalizeServerUrl(session.serverUrl).toLowerCase() === selectedServerUrl.toLowerCase() &&
                    session.userId === user.id;

                  const savedForUser =
                    savedSessionsForSelectedServer[user.id] ||
                    savedSessionsForSelectedServer[user.name.toLowerCase()];
                  const isRemembered = Boolean(savedForUser && savedForUser.token);

                  return (
                    <div key={user.id} className="relative group flex flex-col items-center">
                      <button
                        type="button"
                        onClick={() => handleProfileClick(user)}
                        className="flex flex-col items-center gap-3 cursor-pointer outline-none transition-all duration-150"
                      >
                        {/* Avatar Image Frame */}
                        <div className="relative">
                          <div
                            className={`w-20 h-20 sm:w-24 sm:h-24 rounded-full overflow-hidden bg-zinc-800 border-2 transition-all duration-200 group-hover:scale-108 group-hover:shadow-2xl flex items-center justify-center relative ${
                              isActive
                                ? 'border-white ring-4 ring-white/30 scale-105 shadow-xl shadow-white/10'
                                : 'border-white/10 group-hover:border-white shadow-md'
                            }`}
                          >
                            {/* Fallback Monogram initials */}
                            <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-tr from-zinc-800 to-zinc-700 text-white font-black text-xl sm:text-2xl select-none">
                              {user.name.slice(0, 2).toUpperCase()}
                            </div>

                            {/* Real profile picture */}
                            <img
                              src={getUserAvatarUrl(selectedServerUrl, user.id, user.primaryImageTag, activeAuthToken)}
                              alt={user.name}
                              className="absolute inset-0 w-full h-full object-cover group-hover:scale-105 transition-transform duration-300"
                              onError={(e) => {
                                (e.target as HTMLImageElement).style.display = 'none';
                              }}
                            />
                          </div>

                          {/* Active Indicator Checkmark */}
                          {isActive && (
                            <span className="absolute -bottom-1 -right-1 w-6 h-6 rounded-full bg-white text-black flex items-center justify-center shadow-lg border-2 border-[#121215]">
                              <Check className="w-3.5 h-3.5 stroke-[3]" />
                            </span>
                          )}

                          {/* Remembered Quick-Switch Key Badge */}
                          {!isActive && isRemembered && (
                            <span
                              className="absolute -bottom-1 -right-1 w-5 h-5 rounded-full bg-emerald-500 text-black flex items-center justify-center shadow-md border border-[#121215]"
                              title="Remembered on this server (1-click switch)"
                            >
                              <KeyRound className="w-2.5 h-2.5 stroke-[2.5]" />
                            </span>
                          )}

                          {/* Password Lock Indicator */}
                          {!isActive && !isRemembered && user.hasPassword && (
                            <span
                              className="absolute -bottom-1 -right-1 w-5 h-5 rounded-full bg-zinc-800 text-zinc-400 border border-white/20 flex items-center justify-center shadow-md"
                              title="Password required"
                            >
                              <Lock className="w-2.5 h-2.5" />
                            </span>
                          )}
                        </div>

                        {/* User Name & Status */}
                        <div className="flex flex-col items-center gap-0.5">
                          <span
                            className={`text-xs sm:text-sm font-bold tracking-tight transition-colors ${
                              isActive
                                ? 'text-white font-extrabold'
                                : 'text-zinc-400 group-hover:text-white'
                            }`}
                          >
                            {user.name}
                          </span>
                          <span className="text-[10px] text-zinc-500 font-mono">
                            {isActive ? 'Active' : isRemembered ? 'Saved • 1-Click' : 'Password'}
                          </span>
                        </div>
                      </button>

                      {/* Forget / Re-login Quick Actions */}
                      <div className="flex items-center gap-2 mt-1 opacity-0 group-hover:opacity-100 transition-opacity">
                        <button
                          type="button"
                          onClick={() => {
                            setSelectedUserForPassword(user);
                            setView('password');
                            setPassword('');
                            setAuthError(null);
                          }}
                          className="text-[10px] text-zinc-400 hover:text-white underline underline-offset-2 transition-colors cursor-pointer"
                        >
                          Re-login
                        </button>
                        {isRemembered && (
                          <button
                            type="button"
                            onClick={(e) => handleForgetProfile(user.id, user.name, e)}
                            className="text-[10px] text-zinc-500 hover:text-rose-400 transition-colors cursor-pointer"
                            title="Forget saved credentials on this device"
                          >
                            Forget
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}

            {/* Manual Sign In / Unlisted User Prompt */}
            <div className="w-full flex items-center justify-center pt-2 pb-1">
              <button
                onClick={() => {
                  setView('manual_login');
                  setManualUsername('');
                  setManualPassword('');
                  setAuthError(null);
                }}
                className="text-xs font-semibold text-zinc-400 hover:text-white flex items-center gap-1.5 transition-colors cursor-pointer py-1 px-3 rounded-full hover:bg-white/5"
              >
                <LogIn className="w-3.5 h-3.5" />
                <span>Not listed? Sign in with username & password</span>
              </button>
            </div>
          </div>
        )}

        {/* VIEW 2: PASSWORD PROMPT FOR SELECTED USER */}
        {view === 'password' && selectedUserForPassword && (
          <div className="w-full max-w-sm mx-auto flex flex-col items-center py-4 text-center">
            {/* User Avatar */}
            <div className="relative w-24 h-24 rounded-full overflow-hidden bg-zinc-800 border-2 border-white/20 shadow-2xl mb-4 flex items-center justify-center">
              <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-tr from-zinc-700 to-zinc-600 text-white font-black text-3xl select-none">
                {selectedUserForPassword.name.slice(0, 2).toUpperCase()}
              </div>
              <img
                src={getUserAvatarUrl(
                  selectedServerUrl,
                  selectedUserForPassword.id,
                  selectedUserForPassword.primaryImageTag,
                  activeAuthToken
                )}
                alt={selectedUserForPassword.name}
                className="absolute inset-0 w-full h-full object-cover"
                onError={(e) => {
                  (e.target as HTMLImageElement).style.display = 'none';
                }}
              />
            </div>

            <h3 className="text-xl font-black text-white tracking-tight mb-1">
              Sign in as {selectedUserForPassword.name}
            </h3>
            <p className="text-xs text-zinc-400 mb-6">
              Enter password on <span className="text-zinc-200">{currentSelectedServerObj.name}</span>
            </p>

            <form onSubmit={handlePasswordSubmit} className="w-full flex flex-col gap-3">
              <input
                type="password"
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Password"
                className="w-full px-4 py-3 rounded-full bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-sm focus:outline-none focus:border-white/40 focus:ring-1 focus:ring-white/40 transition-all text-center font-mono"
              />

              {authError && (
                <div className="text-xs text-rose-400 font-medium py-1">
                  {authError}
                </div>
              )}

              <button
                type="submit"
                disabled={isSubmitting}
                className="w-full mt-2 py-3 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all duration-150 cursor-pointer shadow-lg active:scale-98 disabled:opacity-50 flex items-center justify-center gap-2"
              >
                {isSubmitting ? (
                  <>
                    <Loader2 className="w-4 h-4 animate-spin text-black" />
                    <span>Signing in...</span>
                  </>
                ) : (
                  <span>Sign In</span>
                )}
              </button>
            </form>
          </div>
        )}

        {/* VIEW 3: MANUAL USERNAME + PASSWORD LOGIN */}
        {view === 'manual_login' && (
          <div className="w-full max-w-sm mx-auto flex flex-col items-center py-4 text-center">
            <div className="w-16 h-16 rounded-full bg-white/5 border border-white/10 flex items-center justify-center mb-4 text-white">
              <UserIcon className="w-7 h-7" />
            </div>

            <h3 className="text-xl font-black text-white tracking-tight mb-1">
              Sign In to {currentSelectedServerObj.name}
            </h3>
            <p className="text-xs text-zinc-400 mb-6">
              Enter your Jellyfin account credentials for this server
            </p>

            <form onSubmit={handleManualLoginSubmit} className="w-full flex flex-col gap-3">
              <input
                type="text"
                autoFocus
                value={manualUsername}
                onChange={(e) => setManualUsername(e.target.value)}
                placeholder="Username"
                className="w-full px-4 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-xs focus:outline-none focus:border-white/40 transition-all"
                required
              />

              <input
                type="password"
                value={manualPassword}
                onChange={(e) => setManualPassword(e.target.value)}
                placeholder="Password (leave empty if none)"
                className="w-full px-4 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-xs focus:outline-none focus:border-white/40 transition-all font-mono"
              />

              {authError && (
                <div className="text-xs text-rose-400 font-medium py-1">
                  {authError}
                </div>
              )}

              <button
                type="submit"
                disabled={isSubmitting}
                className="w-full mt-2 py-3 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all duration-150 cursor-pointer shadow-lg active:scale-98 disabled:opacity-50 flex items-center justify-center gap-2"
              >
                {isSubmitting ? (
                  <>
                    <Loader2 className="w-4 h-4 animate-spin text-black" />
                    <span>Signing in...</span>
                  </>
                ) : (
                  <span>Sign In</span>
                )}
              </button>
            </form>
          </div>
        )}

        {/* VIEW 4: MANAGE SERVERS LIST - CLEAN & UNCLUTTERED */}
        {view === 'servers' && (
          <div className="w-full flex flex-col max-h-[64vh] overflow-y-auto no-scrollbar px-1">
            {/* List of Servers */}
            {servers.length === 0 ? (
              <div className="w-full py-12 flex flex-col items-center justify-center text-center">
                <div className="w-12 h-12 rounded-2xl bg-white/5 border border-white/10 flex items-center justify-center text-zinc-400 mb-3">
                  <Server className="w-6 h-6" />
                </div>
                <h4 className="font-bold text-white text-base mb-1">No Saved Jellyfin Servers</h4>
                <p className="text-xs text-zinc-400 max-w-xs mb-5">
                  Add a Jellyfin server or run the setup wizard to start streaming your media library.
                </p>
                <div className="flex items-center gap-3">
                  {onOpenStartupWizard && (
                    <button
                      type="button"
                      onClick={() => {
                        onClose();
                        onOpenStartupWizard();
                      }}
                      className="px-5 py-2.5 rounded-full bg-emerald-400 hover:bg-emerald-300 text-black font-extrabold text-xs uppercase tracking-wider transition-all shadow-lg shadow-emerald-500/20 cursor-pointer active:scale-95"
                    >
                      Run Setup Wizard
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => {
                      setView('add_server');
                      setNewServerAddress('');
                      setNewServerName('');
                      setNewServerTestResult(null);
                    }}
                    className="px-5 py-2.5 rounded-full bg-white/10 hover:bg-white/20 text-white font-bold text-xs uppercase tracking-wider transition-all cursor-pointer border border-white/10"
                  >
                    + Add Server
                  </button>
                </div>
              </div>
            ) : (
              <div className="w-full flex flex-col gap-3">
                {servers.map((srv) => {
                const isSelected = normalizeServerUrl(srv.url).toLowerCase() === selectedServerUrl.toLowerCase();
                const isCurrentPlayingServer =
                  session && normalizeServerUrl(session.serverUrl).toLowerCase() === normalizeServerUrl(srv.url).toLowerCase();
                const status = serverStatusMap[srv.url];
                const srvSessions = getSavedSessionsForServer(srv.url);
                const savedUsernames = Object.values(srvSessions).map((s) => s.username);
                const uniqueSavedUsers = Array.from(new Set(savedUsernames));

                return (
                  <div
                    key={srv.id}
                    className={`w-full p-4 rounded-2xl border transition-all flex flex-col sm:flex-row sm:items-center justify-between gap-3 ${
                      isSelected
                        ? 'bg-white/10 border-white/30 shadow-lg'
                        : 'bg-white/5 border-white/10 hover:border-white/20'
                    }`}
                  >
                    <div className="flex items-start gap-3.5 flex-1 min-w-0">
                      <div className="w-10 h-10 rounded-xl bg-zinc-800 border border-white/10 flex items-center justify-center shrink-0 text-white mt-0.5">
                        <Server className="w-5 h-5 text-zinc-300" />
                      </div>

                      <div className="flex-1 min-w-0">
                        <div className="flex items-center gap-2 flex-wrap">
                          <h4 className="font-extrabold text-white text-sm tracking-tight truncate">{srv.name}</h4>
                          {isCurrentPlayingServer && (
                            <span className="px-2 py-0.5 rounded-full bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 text-[10px] font-extrabold uppercase">
                              Active
                            </span>
                          )}
                          <span
                            className={`flex items-center gap-1 text-[11px] font-mono px-2 py-0.5 rounded-full ${
                              status?.checking
                                ? 'text-amber-400 bg-amber-400/10'
                                : status?.online === false
                                ? 'text-rose-400 bg-rose-500/10'
                                : 'text-emerald-400 bg-emerald-500/10'
                            }`}
                          >
                            <span
                              className={`w-1.5 h-1.5 rounded-full ${
                                status?.checking
                                  ? 'bg-amber-400 animate-pulse'
                                  : status?.online === false
                                  ? 'bg-rose-500'
                                  : 'bg-emerald-400'
                              }`}
                            />
                            <span>
                              {status?.checking
                                ? 'Checking...'
                                : status?.online === false
                                ? 'Offline'
                                : `${status?.pingMs ?? 15}ms • ${status?.version || 'Online'}`}
                            </span>
                          </span>
                        </div>

                        <div className="text-zinc-400 font-mono text-xs truncate mt-0.5">{srv.url}</div>

                        {/* Saved Profiles for this server */}
                        <div className="flex items-center gap-1.5 flex-wrap mt-2">
                          <span className="text-[10px] font-mono uppercase text-zinc-500">Profiles:</span>
                          {uniqueSavedUsers.length > 0 ? (
                            uniqueSavedUsers.map((uname) => (
                              <span
                                key={uname}
                                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-white/5 border border-white/10 text-[10px] text-zinc-300 font-medium"
                              >
                                <button
                                  type="button"
                                  onClick={() => handleSelectServer(srv, uname)}
                                  className="hover:text-white hover:underline cursor-pointer"
                                  title={`Switch directly to ${uname} on ${srv.name}`}
                                >
                                  {uname}
                                </button>
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    removeSavedSession(uname, srv.url);
                                    setServers(getSavedServers());
                                  }}
                                  className="text-zinc-500 hover:text-rose-400 ml-0.5 cursor-pointer"
                                  title={`Forget ${uname} on this server`}
                                >
                                  ×
                                </button>
                              </span>
                            ))
                          ) : (
                            <span className="text-[10px] text-zinc-500 italic">No saved profiles</span>
                          )}
                        </div>
                      </div>
                    </div>

                    {/* Server Row Actions */}
                    <div className="flex items-center gap-2 self-end sm:self-center shrink-0">
                      {!isCurrentPlayingServer ? (
                        <>
                          <button
                            type="button"
                            disabled={isSubmitting}
                            onClick={() => handleSelectServer(srv)}
                            className="px-3.5 py-1.5 rounded-full bg-white text-black font-extrabold text-xs tracking-tight hover:bg-zinc-200 transition-all cursor-pointer shadow active:scale-95 disabled:opacity-50"
                          >
                            {isSubmitting && selectedServerUrl === normalizeServerUrl(srv.url)
                              ? 'Connecting...'
                              : 'Select Server'}
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setSelectedServerUrl(normalizeServerUrl(srv.url));
                              setView('profiles');
                            }}
                            className="px-3 py-1.5 rounded-full bg-white/5 hover:bg-white/15 text-zinc-300 hover:text-white font-medium text-xs tracking-tight transition-all cursor-pointer border border-white/10"
                            title="Browse profiles on this server"
                          >
                            Profiles
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          onClick={() => {
                            setSelectedServerUrl(normalizeServerUrl(srv.url));
                            setView('profiles');
                          }}
                          className="px-3.5 py-1.5 rounded-full bg-white/10 text-white font-bold text-xs tracking-tight hover:bg-white/20 transition-all cursor-pointer border border-white/10"
                        >
                          View Profiles
                        </button>
                      )}

                      <button
                        type="button"
                        onClick={() => {
                          setEditingServer(srv);
                          setEditServerName(srv.name);
                          setEditServerUrl(srv.url);
                          setView('edit_server');
                        }}
                        className="w-8 h-8 rounded-full bg-white/5 hover:bg-white/15 text-zinc-300 hover:text-white flex items-center justify-center transition-colors cursor-pointer"
                        title="Edit server name or address"
                      >
                        <Edit3 className="w-3.5 h-3.5" />
                      </button>

                      {confirmDeleteServerId === srv.id ? (
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => handleDeleteServer(srv)}
                            className="px-2.5 py-1 rounded-full bg-rose-500 hover:bg-rose-600 text-white text-[10px] font-extrabold transition-colors cursor-pointer"
                          >
                            Delete?
                          </button>
                          <button
                            type="button"
                            onClick={() => setConfirmDeleteServerId(null)}
                            className="px-2 py-1 rounded-full bg-zinc-800 text-zinc-400 text-[10px] transition-colors cursor-pointer"
                          >
                            Cancel
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => setConfirmDeleteServerId(srv.id)}
                          className="w-8 h-8 rounded-full bg-white/5 hover:bg-rose-500/20 text-zinc-400 hover:text-rose-400 flex items-center justify-center transition-colors cursor-pointer"
                          title="Remove server"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

        {/* VIEW 5: ADD NEW SERVER */}
        {view === 'add_server' && (
          <div className="w-full max-w-md mx-auto flex flex-col items-center py-2 text-center">
            <div className="w-14 h-14 rounded-full bg-white/5 border border-white/10 flex items-center justify-center mb-3 text-white">
              <Server className="w-6 h-6 text-emerald-400" />
            </div>

            <h3 className="text-xl font-black text-white tracking-tight mb-1">
              Add Jellyfin Server
            </h3>
            <p className="text-xs text-zinc-400 mb-5">
              Connect CrustyFin to another local or remote Jellyfin instance
            </p>

            <div className="w-full flex flex-col gap-3.5 text-left text-xs">
              <div>
                <label className="text-[11px] font-bold text-zinc-400 uppercase tracking-wider block mb-1.5">
                  Server Address / URL
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    autoFocus
                    value={newServerAddress}
                    onChange={(e) => setNewServerAddress(e.target.value)}
                    placeholder="http://192.168.1.100:8096 or https://jellyfin.example.com"
                    className="flex-1 px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white font-mono text-xs focus:outline-none focus:border-white/40"
                  />
                  <button
                    type="button"
                    onClick={handleTestNewServer}
                    disabled={isTestingNewServer || !newServerAddress.trim()}
                    className="px-3.5 py-2.5 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-white font-bold transition-colors flex items-center gap-1.5 disabled:opacity-50 cursor-pointer"
                  >
                    {isTestingNewServer ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Wifi className="w-3.5 h-3.5" />
                    )}
                    <span>Test</span>
                  </button>
                </div>
              </div>

              {newServerTestResult && (
                <div
                  className={`p-3 rounded-xl border text-xs font-mono flex items-start gap-2 ${
                    newServerTestResult.success
                      ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                      : 'bg-rose-500/10 border-rose-500/30 text-rose-300'
                  }`}
                >
                  {newServerTestResult.success ? (
                    <Check className="w-4 h-4 shrink-0 text-emerald-400 mt-0.5" />
                  ) : (
                    <AlertCircle className="w-4 h-4 shrink-0 text-rose-400 mt-0.5" />
                  )}
                  <span>{newServerTestResult.message}</span>
                </div>
              )}

              <div>
                <label className="text-[11px] font-bold text-zinc-400 uppercase tracking-wider block mb-1.5">
                  Friendly Server Name (optional)
                </label>
                <input
                  type="text"
                  value={newServerName}
                  onChange={(e) => setNewServerName(e.target.value)}
                  placeholder="e.g. Living Room, Cloud Seedbox, Home NAS"
                  className="w-full px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white text-xs focus:outline-none focus:border-white/40"
                />
              </div>

              <div className="flex items-center justify-end gap-2.5 pt-3 mt-2 border-t border-white/5">
                <button
                  type="button"
                  onClick={() => handleSaveNewServer(false)}
                  disabled={!newServerAddress.trim()}
                  className="px-4 py-2.5 rounded-full bg-white/10 hover:bg-white/15 text-white font-bold text-xs transition-colors cursor-pointer disabled:opacity-40"
                >
                  Save Only
                </button>
                <button
                  type="button"
                  onClick={() => handleSaveNewServer(true)}
                  disabled={!newServerAddress.trim()}
                  className="px-5 py-2.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-colors cursor-pointer shadow-lg disabled:opacity-40"
                >
                  Save & Switch
                </button>
              </div>
            </div>
          </div>
        )}

        {/* VIEW 6: EDIT EXISTING SERVER */}
        {view === 'edit_server' && editingServer && (
          <div className="w-full max-w-md mx-auto flex flex-col items-center py-2 text-center">
            <h3 className="text-xl font-black text-white tracking-tight mb-1">
              Edit Server: {editingServer.name}
            </h3>
            <p className="text-xs text-zinc-400 mb-5">
              Update server display label or network address
            </p>

            <div className="w-full flex flex-col gap-3.5 text-left text-xs">
              <div>
                <label className="text-[11px] font-bold text-zinc-400 uppercase tracking-wider block mb-1.5">
                  Server Name
                </label>
                <input
                  type="text"
                  value={editServerName}
                  onChange={(e) => setEditServerName(e.target.value)}
                  className="w-full px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white text-xs focus:outline-none focus:border-white/40"
                />
              </div>

              <div>
                <label className="text-[11px] font-bold text-zinc-400 uppercase tracking-wider block mb-1.5">
                  Server Address / URL
                </label>
                <input
                  type="text"
                  value={editServerUrl}
                  onChange={(e) => setEditServerUrl(e.target.value)}
                  className="w-full px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white font-mono text-xs focus:outline-none focus:border-white/40"
                />
              </div>

              <div className="flex items-center justify-end gap-2.5 pt-3 mt-2 border-t border-white/5">
                <button
                  type="button"
                  onClick={() => {
                    setEditingServer(null);
                    setView('servers');
                  }}
                  className="px-4 py-2.5 rounded-full bg-white/5 hover:bg-white/10 text-zinc-300 font-bold text-xs transition-colors cursor-pointer"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={handleSaveEditServer}
                  className="px-5 py-2.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-colors cursor-pointer shadow-lg"
                >
                  Save Changes
                </button>
              </div>
            </div>
          </div>
        )}

        {/* BOTTOM CONTROLS STRIP */}
        <div className="w-full pt-4 mt-auto border-t border-white/5 flex flex-wrap items-center justify-between gap-3 text-xs shrink-0">
          <button
            type="button"
            onClick={() => {
              onClose();
              onOpenSettings();
            }}
            className="flex items-center gap-2 px-4 py-2 rounded-full bg-white/5 hover:bg-white/10 text-zinc-300 hover:text-white border border-white/10 transition-colors cursor-pointer"
          >
            <Settings className="w-3.5 h-3.5 text-zinc-400" />
            <span>Settings & Preferences</span>
          </button>

          {session && (
            <button
              type="button"
              onClick={() => {
                onSignOut();
                onClose();
              }}
              className="flex items-center gap-2 px-4 py-2 rounded-full bg-rose-500/10 hover:bg-rose-500/20 text-rose-300 border border-rose-500/20 transition-colors cursor-pointer"
            >
              <LogOut className="w-3.5 h-3.5" />
              <span>Sign Out Current Profile</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
};

export default ProfileSwitcherModal;