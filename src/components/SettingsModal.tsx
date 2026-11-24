import React, { useState, useEffect, useRef } from 'react';
import {
  X,
  Cpu,
  HardDrive,
  Volume2,
  Server,
  User,
  Lock,
  Wifi,
  Check,
  AlertCircle,
  Loader2,
  LogOut,
  Subtitles,
  Languages,
  Plus,
  Trash2,
  Edit3,
  Users,
} from 'lucide-react';
import {
  testServerConnection,
  authenticateJellyfin,
  saveSession,
  clearSession,
  JellyfinSession,
  JellyfinServer,
  getSavedServers,
  saveServer,
  removeServer,
  updateServer,
  checkServerStatus,
  getSavedSessionsForServer,
  removeSavedSession,
  normalizeServerUrl,
  getUserMediaPreferences,
  saveUserMediaPreferences,
  getMpvEngineSettings,
  saveMpvEngineSettings,
} from '../services/jellyfinApi';
import { UserMediaPreferences, MpvEngineSettings } from '../types/media';

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  currentSession: JellyfinSession | null;
  onSessionUpdated: (session: JellyfinSession | null) => void;
  onOpenProfileSwitcher?: () => void;
  onOpenStartupWizard?: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  isOpen,
  onClose,
  currentSession,
  onSessionUpdated,
  onOpenProfileSwitcher,
  onOpenStartupWizard,
}) => {
  const [activeTab, setActiveTab] = useState<'server' | 'playback' | 'mpv'>('server');

  // MPV Engine Settings (Loaded from and saved to localStorage)
  const [mpvSettings, setMpvSettings] = useState<MpvEngineSettings>(getMpvEngineSettings);

  // Global Audio & Subtitles Preferences (Loaded from and saved to localStorage)
  const [mediaPrefs, setMediaPrefs] = useState<UserMediaPreferences>(getUserMediaPreferences);

  // Saved servers list
  const [savedServersList, setSavedServersList] = useState<JellyfinServer[]>(getSavedServers);

  // Server Connection Settings
  const [serverUrl, setServerUrl] = useState(
    currentSession?.serverUrl || ''
  );
  const [serverFriendlyName, setServerFriendlyName] = useState<string>('');
  const [username, setUsername] = useState(currentSession?.username || '');
  const [password, setPassword] = useState('');
  const [isTesting, setIsTesting] = useState(false);
  const [isConnecting, setIsConnecting] = useState(false);
  const [testResult, setTestResult] = useState<{ success: boolean; message: string; serverName?: string; version?: string } | null>(null);
  const [authError, setAuthError] = useState<string | null>(null);
  const [saveSuccess, setSaveSuccess] = useState(false);
  const [showAutoSaved, setShowAutoSaved] = useState(false);
  const autoSaveTimerRef = useRef<number | null>(null);

  // Re-sync on modal open so any external changes or fresh storage are picked up
  useEffect(() => {
    if (isOpen) {
      setMpvSettings(getMpvEngineSettings());
      setMediaPrefs(getUserMediaPreferences());
      setSavedServersList(getSavedServers());
      if (currentSession) {
        setServerUrl(currentSession.serverUrl);
        setUsername(currentSession.username);
      }
    }
  }, [isOpen, currentSession]);

  // Escape key listener for dialog
  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  const triggerSavedFeedback = () => {
    setShowAutoSaved(true);
    if (autoSaveTimerRef.current) clearTimeout(autoSaveTimerRef.current);
    autoSaveTimerRef.current = window.setTimeout(() => {
      setShowAutoSaved(false);
    }, 1800);
  };

  const handleUpdateMpv = (newSettings: Partial<MpvEngineSettings>) => {
    const updated = { ...mpvSettings, ...newSettings };
    setMpvSettings(updated);
    saveMpvEngineSettings(updated);
    triggerSavedFeedback();
  };

  const handleUpdatePrefs = (newPrefs: Partial<UserMediaPreferences>) => {
    const updated = { ...mediaPrefs, ...newPrefs };
    setMediaPrefs(updated);
    saveUserMediaPreferences(updated);
    triggerSavedFeedback();
  };

  const handleTestConnection = async () => {
    setIsTesting(true);
    setTestResult(null);
    setAuthError(null);
    try {
      const info = await testServerConnection(serverUrl);
      setTestResult({
        success: true,
        message: `Connected to ${info.serverName} (v${info.version})`,
      });
    } catch (err: any) {
      setTestResult({
        success: false,
        message: err.message || 'Could not reach server. Verify URL and port.',
      });
    } finally {
      setIsTesting(false);
    }
  };

  const handleConnectServer = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!username.trim()) {
      setAuthError('Please enter your Jellyfin username.');
      return;
    }

    setIsConnecting(true);
    setAuthError(null);

    try {
      const session = await authenticateJellyfin(serverUrl, username, password);
      saveSession(session);
      onSessionUpdated(session);
      setSaveSuccess(true);
      setTimeout(() => {
        setSaveSuccess(false);
        onClose();
      }, 700);
    } catch (err: any) {
      setAuthError(err.message || 'Authentication failed. Please check credentials.');
    } finally {
      setIsConnecting(false);
    }
  };

  const handleLogout = () => {
    clearSession();
    onSessionUpdated(null);
    setPassword('');
    setTestResult(null);
    setSaveSuccess(false);
    triggerSavedFeedback();
  };

  const handleSaveOnlyServer = (e?: React.MouseEvent) => {
    if (e) e.preventDefault();
    const cleanUrl = normalizeServerUrl(serverUrl);
    if (!cleanUrl) {
      setAuthError('Please enter a server address.');
      return;
    }
    const srvName = serverFriendlyName.trim() || testResult?.serverName || 'Jellyfin Server';
    saveServer({
      id: `srv-${Date.now()}`,
      name: srvName,
      url: cleanUrl,
      version: testResult?.version,
      lastConnected: new Date().toISOString(),
    });
    setSavedServersList(getSavedServers());
    setSaveSuccess(true);
    setAuthError(null);
    setTimeout(() => setSaveSuccess(false), 2000);
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/85 backdrop-blur-md select-none"
    >
      <div className="bg-[#17171A] border border-white/10 rounded-2xl w-full max-w-2xl overflow-hidden shadow-2xl flex flex-col">
        {/* Header Bar */}
        <div className="flex items-center justify-between px-5 py-4 border-b border-white/10 bg-[#0D0D0F]">
          <div className="flex items-center gap-3">
            <h2 id="settings-modal-title" className="text-xs sm:text-sm font-black tracking-widest text-white uppercase">
              SETTINGS & PREFERENCES
            </h2>
            {showAutoSaved && (
              <span className="flex items-center gap-1 px-2.5 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 animate-in fade-in duration-150">
                <Check className="w-3 h-3 stroke-[3]" />
                Saved
              </span>
            )}
          </div>
          <button
            onClick={onClose}
            className="w-7 h-7 rounded-lg bg-zinc-800 text-zinc-400 hover:text-white flex items-center justify-center transition-colors"
            aria-label="Close"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Navigation Tabs */}
        <div className="flex items-center border-b border-white/10 bg-[#121214] px-5">
          <button
            onClick={() => setActiveTab('server')}
            className={`py-2.5 px-4 text-xs font-bold tracking-wider uppercase border-b-2 transition-all flex items-center gap-2 whitespace-nowrap ${
              activeTab === 'server'
                ? 'border-white text-white font-black'
                : 'border-transparent text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Server className="w-3.5 h-3.5" />
            <span>Servers & Profiles</span>
          </button>

          <button
            onClick={() => setActiveTab('playback')}
            className={`py-2.5 px-4 text-xs font-bold tracking-wider uppercase border-b-2 transition-all flex items-center gap-2 whitespace-nowrap ${
              activeTab === 'playback'
                ? 'border-white text-white font-black'
                : 'border-transparent text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Languages className="w-3.5 h-3.5" />
            <span>Audio & Subtitles</span>
          </button>

          <button
            onClick={() => setActiveTab('mpv')}
            className={`py-2.5 px-4 text-xs font-bold tracking-wider uppercase border-b-2 transition-all flex items-center gap-2 whitespace-nowrap ${
              activeTab === 'mpv'
                ? 'border-white text-white font-black'
                : 'border-transparent text-zinc-400 hover:text-zinc-200'
            }`}
          >
            <Cpu className="w-3.5 h-3.5" />
            <span>MPV Engine & Hardware</span>
          </button>
        </div>

        {/* Tab 1: Jellyfin Servers & Profiles Management */}
        {activeTab === 'server' && (
          <div className="p-5 flex flex-col gap-4 text-xs max-h-[68vh] overflow-y-auto no-scrollbar">
            {/* Active Session Status */}
            {currentSession ? (
              <div className="px-4 py-3 rounded-2xl bg-zinc-900/90 border border-white/10 flex items-center justify-between">
                <div className="flex items-center gap-3">
                  <div className="w-8 h-8 rounded-full bg-white text-black font-extrabold flex items-center justify-center text-xs shadow">
                    {currentSession.username.slice(0, 2).toUpperCase()}
                  </div>
                  <div>
                    <div className="font-extrabold text-white text-xs leading-none flex items-center gap-2">
                      <span>{currentSession.username}</span>
                      <span className="text-[10px] text-emerald-400 font-mono font-normal flex items-center gap-1">
                        <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
                        Connected on {currentSession.serverName || 'Jellyfin'}
                      </span>
                    </div>
                    <div className="text-zinc-400 font-mono text-[10px] truncate max-w-[280px] mt-1">
                      {currentSession.serverUrl}
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  {onOpenProfileSwitcher && (
                    <button
                      type="button"
                      onClick={() => {
                        onClose();
                        onOpenProfileSwitcher();
                      }}
                      className="px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/15 text-white font-bold text-[11px] transition-colors flex items-center gap-1.5 cursor-pointer"
                    >
                      <Users className="w-3 h-3 text-zinc-300" />
                      <span>Switch Profile</span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={handleLogout}
                    className="px-2.5 py-1.5 rounded-lg bg-red-950/40 border border-red-500/30 text-red-400 hover:bg-red-900/50 hover:text-white flex items-center gap-1.5 font-bold text-[11px] transition-colors cursor-pointer"
                  >
                    <LogOut className="w-3 h-3" />
                    <span>Disconnect</span>
                  </button>
                </div>
              </div>
            ) : (
              <div className="px-4 py-3 rounded-2xl bg-amber-500/10 border border-amber-500/20 flex items-center justify-between">
                <div className="flex items-center gap-3">
                  <div className="w-8 h-8 rounded-full bg-amber-500/20 text-amber-400 font-extrabold flex items-center justify-center text-xs">
                    <Server className="w-4 h-4" />
                  </div>
                  <div>
                    <div className="font-extrabold text-white text-xs leading-none">
                      Disconnected
                    </div>
                    <div className="text-zinc-400 font-mono text-[10px] mt-1">
                      No active Jellyfin connection. Select a configured server or connect below.
                    </div>
                  </div>
                </div>
              </div>
            )}

            {/* Configured Servers Section */}
            <div className="flex flex-col gap-2">
              <div className="flex items-center justify-between">
                <span className="text-zinc-400 font-bold uppercase tracking-wider text-[11px] flex items-center gap-1.5">
                  <Server className="w-3.5 h-3.5 text-zinc-300" />
                  Configured Servers ({savedServersList.length})
                </span>
                {onOpenProfileSwitcher && (
                  <button
                    type="button"
                    onClick={() => {
                      onClose();
                      onOpenProfileSwitcher();
                    }}
                    className="text-[11px] text-zinc-400 hover:text-white underline underline-offset-2 transition-colors cursor-pointer"
                  >
                    Manage in Profile Hub
                  </button>
                )}
              </div>

              <div className="flex flex-col gap-2">
                {savedServersList.length === 0 ? (
                  <div className="p-4 rounded-xl border border-white/5 bg-white/[0.02] text-center flex flex-col items-center justify-center">
                    <p className="text-xs text-zinc-400 mb-2">No saved Jellyfin servers.</p>
                    {onOpenStartupWizard && (
                      <button
                        type="button"
                        onClick={() => {
                          onClose();
                          onOpenStartupWizard();
                        }}
                        className="px-4 py-1.5 rounded-full bg-emerald-400 hover:bg-emerald-300 text-black font-extrabold text-[11px] uppercase tracking-wider transition-all cursor-pointer shadow active:scale-95"
                      >
                        Launch Setup Wizard
                      </button>
                    )}
                  </div>
                ) : (
                  savedServersList.map((srv) => {
                  const isActive =
                    currentSession &&
                    normalizeServerUrl(currentSession.serverUrl).toLowerCase() ===
                      normalizeServerUrl(srv.url).toLowerCase();
                  const srvSessions = getSavedSessionsForServer(srv.url);
                  const savedUsernames = Object.values(srvSessions).map((s) => s.username);
                  const uniqueUsers = Array.from(new Set(savedUsernames));

                  return (
                    <div
                      key={srv.id}
                      className={`p-3 rounded-xl border flex items-center justify-between gap-3 text-left transition-all ${
                        isActive
                          ? 'bg-white/10 border-white/30'
                          : 'bg-zinc-900/60 border-white/10 hover:border-white/20'
                      }`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="font-extrabold text-white text-xs truncate">{srv.name}</span>
                          {isActive && (
                            <span className="text-[9px] uppercase font-mono px-1.5 py-0.2 rounded-full bg-emerald-500/20 text-emerald-300 font-bold">
                              Active
                            </span>
                          )}
                        </div>
                        <div className="text-zinc-400 font-mono text-[10px] truncate mt-0.5">{srv.url}</div>

                        {/* Saved profiles */}
                        {uniqueUsers.length > 0 && (
                          <div className="flex items-center gap-1.5 mt-1.5 flex-wrap">
                            <span className="text-[9px] text-zinc-500 font-mono uppercase">Profiles:</span>
                            {uniqueUsers.map((u) => (
                              <span
                                key={u}
                                className="px-1.5 py-0.2 rounded bg-white/5 border border-white/10 text-[10px] text-zinc-300"
                              >
                                {u}
                              </span>
                            ))}
                          </div>
                        )}
                      </div>

                      <div className="flex items-center gap-2 shrink-0">
                        {!isActive && (
                          <button
                            type="button"
                            onClick={() => {
                              setServerUrl(srv.url);
                              if (srv.name) setServerFriendlyName(srv.name);
                              const cleanUrl = normalizeServerUrl(srv.url);
                              const srvSessions = getSavedSessionsForServer(cleanUrl);
                              const currentUsername = currentSession?.username;
                              const candidateSession =
                                (currentUsername && srvSessions[currentUsername.toLowerCase()]) ||
                                Object.values(srvSessions)[0];

                              if (candidateSession && candidateSession.token) {
                                const switched: JellyfinSession = {
                                  ...candidateSession,
                                  serverUrl: cleanUrl,
                                  serverName: srv.name || candidateSession.serverName || 'Jellyfin Server',
                                };
                                saveSession(switched);
                                onSessionUpdated(switched);
                                onClose();
                              } else if (onOpenProfileSwitcher) {
                                onClose();
                                onOpenProfileSwitcher();
                              }
                            }}
                            className="px-2.5 py-1 rounded-lg bg-white text-black font-extrabold text-[11px] hover:bg-zinc-200 transition-colors cursor-pointer"
                          >
                            Switch
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            removeServer(srv.id);
                            if (currentSession && normalizeServerUrl(currentSession.serverUrl).toLowerCase() === normalizeServerUrl(srv.url).toLowerCase()) {
                              clearSession();
                              onSessionUpdated(null);
                            }
                            setSavedServersList(getSavedServers());
                          }}
                          className="w-7 h-7 rounded-lg bg-white/5 hover:bg-rose-500/20 text-zinc-400 hover:text-rose-400 flex items-center justify-center transition-colors cursor-pointer"
                          title="Remove server"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
            </div>

            {/* Connect / Add Server Form */}
            <form onSubmit={handleConnectServer} className="pt-3 border-t border-white/5 flex flex-col gap-3">
              <span className="text-zinc-300 font-bold uppercase tracking-wider text-[11px]">
                Connect or Add Server
              </span>

              {/* Server URL Input */}
              <div>
                <label className="text-zinc-400 font-bold uppercase tracking-wider flex items-center gap-1.5 mb-1 text-[10px]">
                  Server Address
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={serverUrl}
                    onChange={(e) => setServerUrl(e.target.value)}
                    placeholder="https://jellyfin.example.com or http://192.168.x.x:8096"
                    className="flex-1 bg-zinc-900 border border-white/10 rounded-lg px-3 py-2 text-white font-mono text-xs focus:outline-none focus:border-white/30"
                  />
                  <button
                    type="button"
                    onClick={handleTestConnection}
                    disabled={isTesting}
                    className="px-3.5 py-2 rounded-lg bg-zinc-800 border border-white/10 text-white font-bold hover:bg-zinc-700 flex items-center gap-1.5 disabled:opacity-50 shrink-0 cursor-pointer"
                  >
                    {isTesting ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Wifi className="w-3.5 h-3.5" />
                    )}
                    <span>Test</span>
                  </button>
                </div>

                {serverUrl.startsWith('http://') && !/http:\/\/(localhost|127\.0\.0\.1|192\.168\.|10\.|172\.(1[6-9]|2[0-9]|3[0-1])\.)/i.test(serverUrl) && (
                  <div className="mt-1.5 flex items-center gap-1.5 text-[10px] text-amber-400 font-medium">
                    <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                    <span>Unencrypted HTTP connection. HTTPS is recommended for remote servers.</span>
                  </div>
                )}

                {testResult && (
                  <div
                    className={`mt-1.5 flex items-center gap-2 text-[11px] font-mono px-3 py-1.5 rounded-lg ${
                      testResult.success
                        ? 'bg-emerald-950/40 border border-emerald-500/30 text-emerald-400'
                        : 'bg-red-950/40 border border-red-500/30 text-red-400'
                    }`}
                  >
                    {testResult.success ? (
                      <Check className="w-3 h-3 shrink-0" />
                    ) : (
                      <AlertCircle className="w-3 h-3 shrink-0" />
                    )}
                    <span>{testResult.message}</span>
                  </div>
                )}
              </div>

              {/* Server Friendly Name */}
              <div>
                <label className="text-zinc-400 font-bold uppercase tracking-wider flex items-center gap-1.5 mb-1 text-[10px]">
                  Friendly Name (Optional)
                </label>
                <input
                  type="text"
                  value={serverFriendlyName}
                  onChange={(e) => setServerFriendlyName(e.target.value)}
                  placeholder="e.g. Living Room Jellyfin"
                  className="w-full bg-zinc-900 border border-white/10 rounded-lg px-3 py-2 text-white text-xs focus:outline-none focus:border-white/30"
                />
              </div>

              {/* Username & Password in 2 Columns */}
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="text-zinc-400 font-bold uppercase tracking-wider flex items-center gap-1.5 mb-1 text-[10px]">
                    <User className="w-3 h-3 text-zinc-300" />
                    Username
                  </label>
                  <input
                    type="text"
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="Denin"
                    className="w-full bg-zinc-900 border border-white/10 rounded-lg px-3 py-2 text-white text-xs focus:outline-none focus:border-white/30"
                  />
                </div>

                <div>
                  <label className="text-zinc-400 font-bold uppercase tracking-wider flex items-center gap-1.5 mb-1 text-[10px]">
                    <Lock className="w-3 h-3 text-zinc-300" />
                    Password
                  </label>
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder="••••••••••••"
                    className="w-full bg-zinc-900 border border-white/10 rounded-lg px-3 py-2 text-white text-xs focus:outline-none focus:border-white/30 font-mono"
                  />
                </div>
              </div>

              {authError && (
                <div className="p-2.5 rounded-lg bg-red-950/40 border border-red-500/30 text-red-400 flex items-center gap-2 font-mono text-[11px]">
                  <AlertCircle className="w-3.5 h-3.5 shrink-0" />
                  <span>{authError}</span>
                </div>
              )}

              {saveSuccess && (
                <div className="p-2.5 rounded-lg bg-emerald-950/40 border border-emerald-500/30 text-emerald-400 flex items-center gap-2 font-mono text-[11px]">
                  <Check className="w-3.5 h-3.5 shrink-0" />
                  <span>Connected and saved profile successfully!</span>
                </div>
              )}

              {/* Footer Buttons */}
              <div className="flex items-center justify-end gap-2.5 pt-2 border-t border-white/10 mt-1">
                <button
                  type="button"
                  onClick={onClose}
                  className="px-4 py-2 rounded-lg text-zinc-400 hover:text-white font-bold cursor-pointer"
                >
                  Close
                </button>
                <button
                  type="button"
                  onClick={handleSaveOnlyServer}
                  className="px-4 py-2 rounded-lg bg-zinc-800 hover:bg-zinc-700 text-zinc-200 border border-white/10 font-bold text-xs transition-colors cursor-pointer"
                >
                  Save Server Only
                </button>
                <button
                  type="submit"
                  disabled={isConnecting}
                  className="px-5 py-2 rounded-lg bg-white text-black font-extrabold hover:bg-zinc-200 flex items-center gap-2 disabled:opacity-50 shadow-md cursor-pointer"
                >
                  {isConnecting ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin text-black" />
                  ) : (
                    <Check className="w-3.5 h-3.5 stroke-[3]" />
                  )}
                  <span>Connect & Save</span>
                </button>
              </div>
            </form>
          </div>
        )}

        {/* Tab 2: Audio & Subtitle Preferences (Zero Scrolling) */}
        {activeTab === 'playback' && (
          <div className="p-5 flex flex-col gap-4 text-xs">
            {/* Preferred Audio Language */}
            <div>
              <div className="flex items-center justify-between mb-2">
                <label className="text-zinc-200 font-bold uppercase tracking-wider flex items-center gap-1.5 text-[11px]">
                  <Volume2 className="w-3.5 h-3.5 text-white" />
                  Default Audio Track Preference
                </label>
                <span className="text-zinc-500 text-[10px] font-mono">Auto-saved</span>
              </div>

              <div className="flex items-center gap-1.5 flex-wrap">
                {[
                  { id: 'original', label: 'Movie Native Language' },
                  { id: 'eng', label: 'English' },
                  { id: 'jpn', label: 'Japanese' },
                  { id: 'fre', label: 'French' },
                  { id: 'spa', label: 'Spanish' },
                  { id: 'ger', label: 'German' },
                  { id: 'any', label: 'Server Default' },
                ].map((item) => {
                  const isSelected = mediaPrefs.preferredAudioLanguage === item.id;
                  return (
                    <button
                      key={item.id}
                      onClick={() => handleUpdatePrefs({ preferredAudioLanguage: item.id })}
                      className={`px-3 py-1.5 rounded-lg border text-xs transition-all ${
                        isSelected
                          ? 'bg-white text-black border-white shadow font-bold'
                          : 'bg-zinc-900 border-white/5 text-zinc-300 hover:border-white/20'
                      }`}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Default Subtitle Behavior */}
            <div className="pt-3 border-t border-white/5">
              <div className="flex items-center justify-between mb-2">
                <label className="text-zinc-200 font-bold uppercase tracking-wider flex items-center gap-1.5 text-[11px]">
                  <Subtitles className="w-3.5 h-3.5 text-white" />
                  Default Subtitle Behavior
                </label>
                <span className="text-zinc-500 text-[10px] font-mono">Auto-saved</span>
              </div>

              <div className="grid grid-cols-3 gap-2">
                {[
                  { id: 'off', label: 'Off', desc: 'No subtitles by default' },
                  { id: 'forced', label: 'Forced Only', desc: 'Foreign dialogue only' },
                  { id: 'always', label: 'Always On', desc: 'Show for all media' },
                ].map((item) => {
                  const isSelected = mediaPrefs.defaultSubtitleMode === item.id;
                  return (
                    <button
                      key={item.id}
                      onClick={() =>
                        handleUpdatePrefs({
                          defaultSubtitleMode: item.id as 'off' | 'forced' | 'always',
                        })
                      }
                      className={`p-2.5 rounded-xl border text-left transition-all ${
                        isSelected
                          ? 'bg-white text-black border-white shadow font-bold'
                          : 'bg-zinc-900 border-white/5 text-zinc-300 hover:border-white/20'
                      }`}
                    >
                      <div className="font-bold text-xs">{item.label}</div>
                      <div
                        className={`text-[10px] mt-0.5 ${
                          isSelected ? 'text-zinc-800 font-medium' : 'text-zinc-500'
                        }`}
                      >
                        {item.desc}
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Preferred Subtitle Language */}
            <div className="pt-3 border-t border-white/5">
              <label className="text-zinc-200 font-bold uppercase tracking-wider block mb-2 text-[11px]">
                Preferred Subtitle Language
              </label>
              <div className="flex items-center gap-2 flex-wrap">
                {[
                  { id: 'eng', label: 'English' },
                  { id: 'fre', label: 'French' },
                  { id: 'spa', label: 'Spanish' },
                  { id: 'jpn', label: 'Japanese' },
                  { id: 'ger', label: 'German' },
                  { id: 'native', label: 'Native / Any' },
                ].map((item) => {
                  const isSelected = mediaPrefs.preferredSubtitleLanguage === item.id;
                  return (
                    <button
                      key={item.id}
                      onClick={() => handleUpdatePrefs({ preferredSubtitleLanguage: item.id })}
                      className={`px-3 py-1.5 rounded-lg text-xs font-mono border transition-all ${
                        isSelected
                          ? 'bg-white text-black border-white font-bold shadow'
                          : 'bg-zinc-900 text-zinc-300 border-white/5 hover:border-white/20'
                      }`}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Footer */}
            <div className="flex items-center justify-end gap-3 pt-3 border-t border-white/10 mt-1">
              <button
                type="button"
                onClick={onClose}
                className="px-6 py-2 rounded-lg bg-white text-black font-extrabold hover:bg-zinc-200 transition-colors shadow-md"
              >
                Done
              </button>
            </div>
          </div>
        )}

        {/* Tab 3: MPV Hardware & Engine (Zero Scrolling & Fully Persisted) */}
        {activeTab === 'mpv' && (
          <div className="p-5 flex flex-col gap-4 text-xs">
            {/* Hardware Video Decoder */}
            <div>
              <div className="flex items-center justify-between mb-2">
                <label className="text-zinc-300 font-bold uppercase tracking-wider flex items-center gap-1.5 text-[11px]">
                  <Cpu className="w-3.5 h-3.5 text-zinc-300" />
                  Hardware Video Decoder (Zero-Copy)
                </label>
                <span className="text-zinc-500 text-[10px] font-mono">Auto-saved</span>
              </div>
              <div className="grid grid-cols-3 gap-2">
                {['d3d11va', 'nvdec', 'vulkan'].map((opt) => {
                  const isSelected = mpvSettings.hwdec === opt;
                  return (
                    <button
                      key={opt}
                      onClick={() => handleUpdateMpv({ hwdec: opt })}
                      className={`py-2.5 px-3 rounded-lg font-mono uppercase font-bold text-center border transition-all ${
                        isSelected
                          ? 'bg-white text-black border-white shadow font-black'
                          : 'bg-zinc-900 text-zinc-300 border-white/5 hover:border-white/20'
                      }`}
                    >
                      {opt}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* RAM Buffer Size */}
            <div className="pt-3 border-t border-white/5">
              <div className="flex items-center justify-between mb-2">
                <label className="text-zinc-300 font-bold uppercase tracking-wider flex items-center gap-1.5 text-[11px]">
                  <HardDrive className="w-3.5 h-3.5 text-zinc-300" />
                  Playback RAM Buffer Size
                </label>
                <span className="text-zinc-500 text-[10px] font-mono">Auto-saved</span>
              </div>
              <div className="grid grid-cols-3 gap-2">
                {[
                  { label: '512 MB', val: '512' },
                  { label: '1024 MB', val: '1024' },
                  { label: '2048 MB (4K)', val: '2048' },
                ].map((opt) => {
                  const isSelected = mpvSettings.cacheSize === opt.val;
                  return (
                    <button
                      key={opt.val}
                      onClick={() => handleUpdateMpv({ cacheSize: opt.val })}
                      className={`py-2.5 px-3 rounded-lg font-mono font-bold text-center border transition-all ${
                        isSelected
                          ? 'bg-white text-black border-white shadow font-black'
                          : 'bg-zinc-900 text-zinc-300 border-white/5 hover:border-white/20'
                      }`}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Audio Bitstreaming Toggle */}
            <div className="flex items-center justify-between p-3 rounded-xl bg-zinc-900/90 border border-white/5">
              <div className="flex items-center gap-2.5">
                <Volume2 className="w-4 h-4 text-zinc-300 shrink-0" />
                <div>
                  <div className="font-bold text-white text-xs">Audio Bitstreaming (TrueHD / DTS:X)</div>
                  <div className="text-[10px] text-zinc-400 font-mono">
                    Pass raw multichannel audio directly to AV Receiver
                  </div>
                </div>
              </div>
              <input
                type="checkbox"
                checked={mpvSettings.passthrough}
                onChange={(e) => handleUpdateMpv({ passthrough: e.target.checked })}
                className="w-4 h-4 rounded bg-zinc-700 text-white accent-white cursor-pointer"
              />
            </div>

            {/* Footer */}
            <div className="flex items-center justify-end gap-3 pt-3 border-t border-white/10 mt-1">
              <button
                type="button"
                onClick={onClose}
                className="px-6 py-2 rounded-lg bg-white text-black font-extrabold hover:bg-zinc-200 transition-colors shadow-md"
              >
                Done
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};

export default SettingsModal;
