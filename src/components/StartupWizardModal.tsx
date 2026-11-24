import React, { useState, useEffect, useRef } from 'react';
import {
  Server,
  Wifi,
  Check,
  AlertCircle,
  Loader2,
  ChevronRight,
  ChevronLeft,
  User as UserIcon,
  Lock,
  Sparkles,
  ShieldCheck,
  ArrowRight,
  Tv2,
  Radio,
  Layers,
  CheckCircle2,
  X,
} from 'lucide-react';
import {
  normalizeServerUrl,
  testServerConnection,
  fetchPublicUsers,
  authenticateJellyfin,
  saveServer,
  saveSession,
  getSavedServers,
  getUserAvatarUrl,
  JellyfinServer,
  JellyfinSession,
  JellyfinPublicUser,
} from '../services/jellyfinApi';

interface StartupWizardModalProps {
  isOpen: boolean;
  onClose?: () => void;
  onComplete: (session: JellyfinSession) => void;
  canClose?: boolean;
}

export const StartupWizardModal: React.FC<StartupWizardModalProps> = ({
  isOpen,
  onClose,
  onComplete,
  canClose = false,
}) => {
  // Wizard steps: 'server' -> 'profile' -> 'complete'
  const [currentStep, setCurrentStep] = useState<'server' | 'profile' | 'complete'>('server');

  // Step 1: Server Connection
  const [serverAddress, setServerAddress] = useState('');
  const [serverName, setServerName] = useState('');
  const [isTesting, setIsTesting] = useState(false);
  const [testResult, setTestResult] = useState<{
    success: boolean;
    message: string;
    serverName?: string;
    version?: string;
    serverId?: string;
    pingMs?: number;
  } | null>(null);

  // Step 2: Profile Selection & Auth
  const [users, setUsers] = useState<JellyfinPublicUser[]>([]);
  const [isLoadingUsers, setIsLoadingUsers] = useState(false);
  const [userFetchError, setUserFetchError] = useState<string | null>(null);
  const [selectedUser, setSelectedUser] = useState<JellyfinPublicUser | null>(null);
  const [password, setPassword] = useState('');
  const [isSubmittingAuth, setIsSubmittingAuth] = useState(false);
  const [authError, setAuthError] = useState<string | null>(null);

  // Manual username login toggle
  const [isManualLogin, setIsManualLogin] = useState(false);
  const [manualUsername, setManualUsername] = useState('');

  // Step 3: Complete Session
  const [completedSession, setCompletedSession] = useState<JellyfinSession | null>(null);

  const serverInputRef = useRef<HTMLInputElement>(null);
  const passwordInputRef = useRef<HTMLInputElement>(null);

  // Reset or focus on open
  useEffect(() => {
    if (isOpen) {
      setCurrentStep('server');
      setServerAddress('');
      setServerName('');
      setTestResult(null);
      setUsers([]);
      setSelectedUser(null);
      setPassword('');
      setAuthError(null);
      setIsManualLogin(false);
      setManualUsername('');
      setCompletedSession(null);
      setTimeout(() => serverInputRef.current?.focus(), 100);
    }
  }, [isOpen]);

  // When step changes to profile, focus password or user selection
  useEffect(() => {
    if (currentStep === 'profile' && selectedUser) {
      setTimeout(() => passwordInputRef.current?.focus(), 100);
    }
  }, [currentStep, selectedUser]);

  if (!isOpen) return null;

  // --- Step 1: Test Server Connection ---
  const handleTestConnection = async (): Promise<boolean> => {
    const cleanUrl = normalizeServerUrl(serverAddress);
    if (!cleanUrl) {
      setTestResult({
        success: false,
        message: 'Please enter a valid server address (e.g. http://192.168.1.100:8096)',
      });
      return false;
    }

    setIsTesting(true);
    setTestResult(null);
    const start = performance.now();

    try {
      const info = await testServerConnection(cleanUrl);
      const pingMs = Math.round(performance.now() - start);

      const detectedName = info.serverName || 'Jellyfin Server';
      if (!serverName.trim()) {
        setServerName(detectedName);
      }

      setTestResult({
        success: true,
        message: `Successfully connected to ${detectedName}`,
        serverName: detectedName,
        version: info.version,
        serverId: info.serverId,
        pingMs,
      });
      setIsTesting(false);
      return true;
    } catch (err: any) {
      setIsTesting(false);
      setTestResult({
        success: false,
        message: err?.message || 'Could not connect to server. Check IP, port, or network connection.',
      });
      return false;
    }
  };

  // Proceed from Step 1 (Server) to Step 2 (Profile)
  const handleProceedToProfiles = async () => {
    const cleanUrl = normalizeServerUrl(serverAddress);
    if (!cleanUrl) return;

    let isOk = testResult?.success;
    if (!isOk) {
      isOk = await handleTestConnection();
    }

    if (!isOk) return;

    // Save server to stored list
    const finalName = serverName.trim() || testResult?.serverName || 'Jellyfin Server';
    const srv: JellyfinServer = {
      id: testResult?.serverId || `srv-${Date.now()}`,
      name: finalName,
      url: cleanUrl,
      version: testResult?.version,
      lastConnected: new Date().toISOString(),
    };
    saveServer(srv);

    // Fetch public users from the server
    setCurrentStep('profile');
    setIsLoadingUsers(true);
    setUserFetchError(null);

    try {
      const publicUsers = await fetchPublicUsers(cleanUrl);
      setUsers(publicUsers);
    } catch (err: any) {
      console.warn('Could not fetch public users:', err);
      setUserFetchError('Could not load public profiles. You can sign in manually below.');
      setIsManualLogin(true);
    } finally {
      setIsLoadingUsers(false);
    }
  };

  // --- Step 2: Profile Selection & Auth ---
  const handleSelectUser = async (user: JellyfinPublicUser) => {
    setSelectedUser(user);
    setPassword('');
    setAuthError(null);

    // If profile has no password, authenticate directly!
    if (!user.hasPassword) {
      await performAuthentication(user.name, '');
    }
  };

  const performAuthentication = async (username: string, pass: string) => {
    const cleanUrl = normalizeServerUrl(serverAddress);
    const finalServerName = serverName.trim() || testResult?.serverName || 'Jellyfin Server';

    setIsSubmittingAuth(true);
    setAuthError(null);

    try {
      const auth = await authenticateJellyfin(cleanUrl, username, pass);
      const newSession: JellyfinSession = {
        ...auth,
        serverUrl: cleanUrl,
        serverName: finalServerName,
        serverId: auth.serverId || testResult?.serverId || `srv-${Date.now()}`,
      };

      saveSession(newSession);

      // Update server with last user info
      saveServer({
        id: newSession.serverId || 'srv-default',
        name: finalServerName,
        url: cleanUrl,
        version: testResult?.version,
        lastConnected: new Date().toISOString(),
        lastUserId: newSession.userId,
        lastUsername: newSession.username,
      });

      setCompletedSession(newSession);
      setCurrentStep('complete');
    } catch (err: any) {
      console.warn('Authentication error in wizard:', err);
      setAuthError(err?.message || 'Authentication failed. Please verify your credentials.');
    } finally {
      setIsSubmittingAuth(false);
    }
  };

  const handlePasswordSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedUser) return;
    performAuthentication(selectedUser.name, password);
  };

  const handleManualLoginSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!manualUsername.trim()) return;
    performAuthentication(manualUsername.trim(), password);
  };

  // --- Step 3: Complete ---
  const handleFinishWizard = () => {
    if (completedSession) {
      onComplete(completedSession);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4 sm:p-6 bg-black/90 backdrop-blur-xl animate-fade-in select-none">
      <div className="relative w-full max-w-2xl bg-[#121215] border border-white/10 rounded-[28px] p-6 sm:p-8 shadow-2xl flex flex-col overflow-hidden max-h-[92vh]">
        {/* Subtle decorative background glow */}
        <div className="absolute top-0 right-1/4 w-96 h-96 bg-emerald-500/10 rounded-full blur-3xl pointer-events-none" />
        <div className="absolute bottom-0 left-1/4 w-96 h-96 bg-cyan-500/10 rounded-full blur-3xl pointer-events-none" />

        {/* Header & Steps Indicator */}
        <div className="relative z-10 flex items-center justify-between pb-5 mb-5 border-b border-white/5">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-xl bg-white/5 border border-white/10 flex items-center justify-center text-white shrink-0">
              <Tv2 className="w-5 h-5 text-emerald-400" />
            </div>
            <div>
              <h2 className="text-base sm:text-lg font-black text-white tracking-tight leading-tight flex items-center gap-2">
                <span>CrustyFin Setup</span>
                <span className="text-[10px] font-mono font-bold uppercase px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                  Wizard
                </span>
              </h2>
              <p className="text-xs text-zinc-400">First-time configuration & profile setup</p>
            </div>
          </div>

          {/* Stepper Dots / Labels */}
          <div className="flex items-center gap-2 text-xs font-mono">
            <div
              className={`flex items-center gap-1.5 px-3 py-1 rounded-full border transition-all ${
                currentStep === 'server'
                  ? 'bg-white text-black font-bold border-white shadow-sm'
                  : 'bg-white/5 text-zinc-400 border-white/10'
              }`}
            >
              <span>1</span>
              <span className="hidden sm:inline">Server</span>
            </div>
            <div className="w-2 h-[1px] bg-white/20" />
            <div
              className={`flex items-center gap-1.5 px-3 py-1 rounded-full border transition-all ${
                currentStep === 'profile'
                  ? 'bg-white text-black font-bold border-white shadow-sm'
                  : 'bg-white/5 text-zinc-400 border-white/10'
              }`}
            >
              <span>2</span>
              <span className="hidden sm:inline">Profile</span>
            </div>
            <div className="w-2 h-[1px] bg-white/20" />
            <div
              className={`flex items-center gap-1.5 px-3 py-1 rounded-full border transition-all ${
                currentStep === 'complete'
                  ? 'bg-emerald-400 text-black font-bold border-emerald-400 shadow-sm'
                  : 'bg-white/5 text-zinc-400 border-white/10'
              }`}
            >
              <span>3</span>
              <span className="hidden sm:inline">Ready</span>
            </div>

            {canClose && onClose && (
              <button
                onClick={onClose}
                className="w-8 h-8 rounded-full bg-white/5 hover:bg-white/15 text-zinc-400 hover:text-white flex items-center justify-center transition-colors ml-2 cursor-pointer"
                title="Close wizard"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        {/* Content Body */}
        <div className="relative z-10 flex-1 overflow-y-auto no-scrollbar py-1">
          {/* ================= STEP 1: SERVER SETUP ================= */}
          {currentStep === 'server' && (
            <div className="flex flex-col gap-5 animate-fade-in">
              <div>
                <h3 className="text-xl sm:text-2xl font-black text-white tracking-tight mb-1">
                  Connect your Jellyfin Server
                </h3>
                <p className="text-xs sm:text-sm text-zinc-400 leading-relaxed">
                  Enter your server address below. CrustyFin communicates directly with your server for ultra-low latency direct playback.
                </p>
              </div>

              {/* Server URL Input Group */}
              <div className="flex flex-col gap-1.5">
                <label className="text-[11px] font-mono font-bold text-zinc-400 uppercase tracking-wider flex items-center gap-1.5">
                  <Server className="w-3.5 h-3.5 text-emerald-400" />
                  <span>Server Address / URL</span>
                </label>
                <div className="flex flex-col sm:flex-row gap-2">
                  <input
                    ref={serverInputRef}
                    type="text"
                    value={serverAddress}
                    onChange={(e) => {
                      setServerAddress(e.target.value);
                      setTestResult(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        handleProceedToProfiles();
                      }
                    }}
                    placeholder="http://192.168.1.100:8096 or https://jellyfin.example.com"
                    className="flex-1 px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white placeholder-zinc-500 font-mono text-xs focus:outline-none focus:border-white/40 transition-all"
                  />
                  <button
                    type="button"
                    onClick={handleTestConnection}
                    disabled={isTesting || !serverAddress.trim()}
                    className="px-4 py-2.5 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-white font-bold text-xs transition-all flex items-center justify-center gap-1.5 disabled:opacity-40 cursor-pointer shrink-0 border border-white/10 active:scale-98"
                  >
                    {isTesting ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-400" />
                    ) : (
                      <Wifi className="w-3.5 h-3.5 text-emerald-400" />
                    )}
                    <span>{isTesting ? 'Testing...' : 'Test'}</span>
                  </button>
                </div>
              </div>

              {/* Live Connection Feedback Card */}
              {testResult && (
                <div
                  className={`p-3.5 rounded-xl border text-xs font-mono flex items-start gap-2.5 transition-all ${
                    testResult.success
                      ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                      : 'bg-rose-500/10 border-rose-500/30 text-rose-300'
                  }`}
                >
                  {testResult.success ? (
                    <CheckCircle2 className="w-4 h-4 shrink-0 text-emerald-400 mt-0.5" />
                  ) : (
                    <AlertCircle className="w-4 h-4 shrink-0 text-rose-400 mt-0.5" />
                  )}
                  <div className="flex-1 min-w-0">
                    <div className="font-bold text-xs tracking-tight mb-0.5">
                      {testResult.success ? 'Server Reachable' : 'Connection Failed'}
                    </div>
                    <div className="text-[11px] leading-relaxed opacity-90">{testResult.message}</div>
                    {testResult.success && (
                      <div className="flex items-center gap-3 mt-1.5 text-[10px] opacity-80 pt-1.5 border-t border-emerald-500/20">
                        <span>Latency: {testResult.pingMs}ms</span>
                        {testResult.version && <span>Version: {testResult.version}</span>}
                      </div>
                    )}
                  </div>
                </div>
              )}

              {/* Optional Friendly Name */}
              <div className="flex flex-col gap-1.5">
                <label className="text-[11px] font-mono font-bold text-zinc-400 uppercase tracking-wider">
                  Friendly Server Name (optional)
                </label>
                <input
                  type="text"
                  value={serverName}
                  onChange={(e) => setServerName(e.target.value)}
                  placeholder="e.g. Living Room, Cloud Seedbox, Home NAS"
                  className="px-3.5 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-xs focus:outline-none focus:border-white/40 transition-all"
                />
              </div>

              {/* Quick hints */}
              <div className="p-3.5 rounded-xl bg-white/[0.03] border border-white/5 text-zinc-400 text-xs leading-relaxed">
                <span className="font-bold text-zinc-300">Quick Tips:</span>
                <ul className="list-disc list-inside mt-1.5 space-y-1 text-[11px] text-zinc-400 font-mono">
                  <li>Running on same PC: use <code className="text-white">http://localhost:8096</code></li>
                  <li>Local Home Network: use your server IP, like <code className="text-white">http://192.168.1.100:8096</code></li>
                  <li>Remote access: enter your full domain, like <code className="text-white">https://jellyfin.example.com</code></li>
                </ul>
              </div>

              {/* Action Buttons */}
              <div className="flex items-center justify-end gap-3 pt-3 border-t border-white/5 mt-1">
                <button
                  type="button"
                  onClick={handleProceedToProfiles}
                  disabled={!serverAddress.trim() || isTesting}
                  className="px-6 py-2.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all cursor-pointer shadow-lg active:scale-98 disabled:opacity-40 flex items-center gap-2"
                >
                  <span>Continue to Profiles</span>
                  <ArrowRight className="w-3.5 h-3.5 stroke-[2.5]" />
                </button>
              </div>
            </div>
          )}

          {/* ================= STEP 2: PROFILE SELECTION ================= */}
          {currentStep === 'profile' && (
            <div className="flex flex-col gap-6 animate-fade-in">
              <div className="flex items-center justify-between gap-4">
                <div>
                  <h3 className="text-xl sm:text-2xl font-black text-white tracking-tight mb-1">
                    Who's Watching?
                  </h3>
                  <p className="text-xs sm:text-sm text-zinc-400">
                    Select a profile or log in on <span className="text-white font-medium">{serverName || serverAddress}</span>
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => setCurrentStep('server')}
                  className="px-3.5 py-1.5 rounded-full bg-white/5 hover:bg-white/15 text-zinc-300 hover:text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer border border-white/10"
                >
                  <ChevronLeft className="w-3.5 h-3.5" />
                  <span>Change Server</span>
                </button>
              </div>

              {/* Password prompt for selected user */}
              {selectedUser ? (
                <div className="w-full max-w-sm mx-auto flex flex-col items-center py-4 text-center animate-fade-in">
                  <div className="relative w-24 h-24 rounded-full overflow-hidden bg-zinc-800 border-2 border-white/20 shadow-2xl mb-4 flex items-center justify-center">
                    <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-tr from-zinc-700 to-zinc-600 text-white font-black text-3xl select-none">
                      {selectedUser.name.slice(0, 2).toUpperCase()}
                    </div>
                    <img
                      src={getUserAvatarUrl(serverAddress, selectedUser.id, selectedUser.primaryImageTag)}
                      alt={selectedUser.name}
                      className="absolute inset-0 w-full h-full object-cover"
                      onError={(e) => {
                        (e.target as HTMLImageElement).style.display = 'none';
                      }}
                    />
                  </div>

                  <h4 className="text-xl font-black text-white tracking-tight mb-1">
                    Sign in as {selectedUser.name}
                  </h4>
                  <p className="text-xs text-zinc-400 mb-6">Enter profile password to sign in</p>

                  <form onSubmit={handlePasswordSubmit} className="w-full flex flex-col gap-3">
                    <input
                      ref={passwordInputRef}
                      type="password"
                      autoFocus
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder="Password"
                      className="w-full px-4 py-3 rounded-full bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-sm focus:outline-none focus:border-white/40 focus:ring-1 focus:ring-white/40 transition-all text-center font-mono"
                    />

                    {authError && (
                      <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs font-mono">
                        {authError}
                      </div>
                    )}

                    <div className="flex flex-col gap-2 mt-2">
                      <button
                        type="submit"
                        disabled={isSubmittingAuth}
                        className="w-full py-3 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all cursor-pointer shadow-lg active:scale-98 disabled:opacity-40 flex items-center justify-center gap-2"
                      >
                        {isSubmittingAuth ? (
                          <>
                            <Loader2 className="w-4 h-4 animate-spin text-black" />
                            <span>Signing In...</span>
                          </>
                        ) : (
                          <span>Sign In</span>
                        )}
                      </button>

                      <button
                        type="button"
                        onClick={() => {
                          setSelectedUser(null);
                          setPassword('');
                          setAuthError(null);
                        }}
                        className="py-2 text-xs font-medium text-zinc-400 hover:text-white transition-colors cursor-pointer"
                      >
                        Choose a different profile
                      </button>
                    </div>
                  </form>
                </div>
              ) : isManualLogin ? (
                /* Manual Sign In Form */
                <div className="w-full max-w-sm mx-auto flex flex-col items-center py-4 animate-fade-in text-center">
                  <div className="w-16 h-16 rounded-full bg-white/5 border border-white/10 flex items-center justify-center mb-4 text-white">
                    <UserIcon className="w-7 h-7 text-emerald-400" />
                  </div>
                  <h4 className="text-xl font-black text-white tracking-tight mb-1">
                    Sign In with Credentials
                  </h4>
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
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder="Password (leave empty if none)"
                      className="w-full px-4 py-2.5 rounded-xl bg-white/5 border border-white/10 text-white placeholder-zinc-500 text-xs focus:outline-none focus:border-white/40 transition-all font-mono"
                    />

                    {authError && (
                      <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs font-mono">
                        {authError}
                      </div>
                    )}

                    <div className="flex flex-col gap-2 mt-2">
                      <button
                        type="submit"
                        disabled={isSubmittingAuth || !manualUsername.trim()}
                        className="w-full py-3 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all cursor-pointer shadow-lg active:scale-98 disabled:opacity-40 flex items-center justify-center gap-2"
                      >
                        {isSubmittingAuth ? (
                          <>
                            <Loader2 className="w-4 h-4 animate-spin text-black" />
                            <span>Signing in...</span>
                          </>
                        ) : (
                          <span>Sign In</span>
                        )}
                      </button>

                      {users.length > 0 && (
                        <button
                          type="button"
                          onClick={() => {
                            setIsManualLogin(false);
                            setAuthError(null);
                          }}
                          className="py-2 text-xs font-medium text-zinc-400 hover:text-white transition-colors cursor-pointer"
                        >
                          Back to public profiles
                        </button>
                      )}
                    </div>
                  </form>
                </div>
              ) : (
                /* Public Users Grid - Matching ProfileSwitcherModal circular avatars */
                <div className="flex flex-col gap-6 animate-fade-in">
                  {isLoadingUsers ? (
                    <div className="py-16 flex flex-col items-center justify-center text-center">
                      <Loader2 className="w-8 h-8 animate-spin text-emerald-400 mb-3" />
                      <span className="text-sm text-zinc-300 font-medium">Scanning profiles on server...</span>
                    </div>
                  ) : users.length === 0 ? (
                    <div className="py-12 flex flex-col items-center justify-center text-center">
                      <p className="text-xs text-zinc-400 mb-4">
                        {userFetchError || 'No public profiles are listed on this server.'}
                      </p>
                      <button
                        type="button"
                        onClick={() => setIsManualLogin(true)}
                        className="px-5 py-2.5 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-colors shadow-lg cursor-pointer"
                      >
                        Sign in Manually
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-6 py-2">
                        {users.map((u) => (
                          <div key={u.id} className="relative group flex flex-col items-center">
                            <button
                              type="button"
                              onClick={() => handleSelectUser(u)}
                              className="flex flex-col items-center gap-2.5 cursor-pointer outline-none transition-all duration-150"
                            >
                              <div className="relative">
                                <div className="w-20 h-20 sm:w-24 sm:h-24 rounded-full overflow-hidden bg-zinc-800 border-2 border-white/10 group-hover:border-white group-hover:scale-105 group-hover:shadow-xl transition-all duration-200 flex items-center justify-center relative shadow-md">
                                  <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-tr from-zinc-800 to-zinc-700 text-white font-black text-xl sm:text-2xl select-none">
                                    {u.name.slice(0, 2).toUpperCase()}
                                  </div>
                                  <img
                                    src={getUserAvatarUrl(serverAddress, u.id, u.primaryImageTag)}
                                    alt={u.name}
                                    className="absolute inset-0 w-full h-full object-cover group-hover:scale-105 transition-transform duration-300"
                                    onError={(e) => {
                                      (e.target as HTMLImageElement).style.display = 'none';
                                    }}
                                  />
                                </div>
                                {u.hasPassword && (
                                  <span
                                    className="absolute -bottom-1 -right-1 w-5 h-5 rounded-full bg-zinc-800 text-zinc-400 border border-white/20 flex items-center justify-center shadow-md"
                                    title="Password required"
                                  >
                                    <Lock className="w-2.5 h-2.5" />
                                  </span>
                                )}
                              </div>
                              <span className="font-bold text-white text-xs sm:text-sm tracking-tight text-center truncate max-w-[120px] group-hover:text-emerald-300 transition-colors">
                                {u.name}
                              </span>
                              <span className="text-[10px] text-zinc-500 font-mono">
                                {u.hasPassword ? 'Password' : '1-Click'}
                              </span>
                            </button>
                          </div>
                        ))}
                      </div>

                      {/* Manual login switch */}
                      <div className="text-center pt-2">
                        <button
                          type="button"
                          onClick={() => {
                            setIsManualLogin(true);
                            setAuthError(null);
                          }}
                          className="text-xs font-semibold text-zinc-400 hover:text-white transition-colors cursor-pointer py-1 px-3 rounded-full hover:bg-white/5"
                        >
                          Not listed? Sign in with username & password
                        </button>
                      </div>
                    </>
                  )}
                </div>
              )}
            </div>
          )}

          {/* ================= STEP 3: ALL SET ================= */}
          {currentStep === 'complete' && completedSession && (
            <div className="flex flex-col items-center py-6 text-center animate-fade-in">
              <div className="w-20 h-20 rounded-full bg-white/5 border border-white/10 flex items-center justify-center mb-5 text-white shadow-xl">
                <Sparkles className="w-10 h-10 text-emerald-400" />
              </div>

              <h3 className="text-2xl sm:text-3xl font-black text-white tracking-tight mb-2">
                Setup Complete!
              </h3>
              <p className="text-xs sm:text-sm text-zinc-400 max-w-md mb-6 leading-relaxed">
                CrustyFin is successfully connected and authenticated. Your library views, resume checkpoints, and direct playback are ready.
              </p>

              {/* Summary Card */}
              <div className="w-full max-w-md p-5 rounded-2xl bg-white/[0.04] border border-white/10 flex flex-col gap-3 mb-6 text-left font-mono text-xs">
                <div className="flex items-center justify-between">
                  <span className="text-zinc-500 uppercase text-[10px]">Server</span>
                  <span className="text-white font-bold">{completedSession.serverName || 'Jellyfin'}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-zinc-500 uppercase text-[10px]">Address</span>
                  <span className="text-zinc-300 truncate max-w-[240px]">{completedSession.serverUrl}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-zinc-500 uppercase text-[10px]">Profile</span>
                  <span className="text-emerald-400 font-bold">{completedSession.username}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-zinc-500 uppercase text-[10px]">Video Engine</span>
                  <span className="text-zinc-300">Native MPV Direct Play</span>
                </div>
              </div>

              {/* Start Streaming CTA */}
              <button
                type="button"
                onClick={handleFinishWizard}
                className="px-8 py-3 rounded-full bg-white text-black font-extrabold text-xs uppercase tracking-wider hover:bg-zinc-200 transition-all cursor-pointer shadow-xl active:scale-98 flex items-center gap-2"
              >
                <span>Launch CrustyFin</span>
                <ArrowRight className="w-4 h-4 stroke-[2.5]" />
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
