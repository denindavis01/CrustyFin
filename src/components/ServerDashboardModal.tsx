import React, { useState, useEffect, useCallback, useRef } from 'react';
import {
  X,
  Server,
  Activity,
  HardDrive,
  Clock,
  Play,
  Square,
  RefreshCw,
  Tv,
  Smartphone,
  Laptop,
  CheckCircle2,
  AlertCircle,
  FolderTree,
  Cpu,
  Layers,
} from 'lucide-react';
import {
  ServerSessionInfo,
  ScheduledTaskInfo,
  ActivityLogEntry,
  ServerSystemInfo,
  ServerVirtualFolder,
} from '../types/media';
import {
  JellyfinSession,
  fetchServerSessions,
  fetchScheduledTasks,
  startScheduledTask,
  stopScheduledTask,
  fetchActivityLogs,
  fetchServerSystemInfo,
  fetchServerVirtualFolders,
  refreshLibraryScan,
} from '../services/jellyfinApi';

interface ServerDashboardModalProps {
  session: JellyfinSession | null;
  isOpen: boolean;
  onClose: () => void;
}

type TabKey = 'sessions' | 'tasks' | 'activity' | 'system';

function formatTicksToTime(ticks?: number): string {
  if (!ticks || ticks <= 0) return '0:00';
  const totalSeconds = Math.floor(ticks / 10000000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return `${hours}:${minutes.toString().padStart(2, '0')}:${seconds.toString().padStart(2, '0')}`;
  }
  return `${minutes}:${seconds.toString().padStart(2, '0')}`;
}

function formatRelativeTime(dateStr?: string): string {
  if (!dateStr) return '';
  try {
    const date = new Date(dateStr);
    const now = new Date();
    const diffSec = Math.floor((now.getTime() - date.getTime()) / 1000);
    if (diffSec < 60) return 'just now';
    if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
    if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
    return `${Math.floor(diffSec / 86400)}d ago`;
  } catch {
    return dateStr;
  }
}

function getDeviceIcon(client?: string, deviceName?: string) {
  const c = (client || '').toLowerCase();
  const d = (deviceName || '').toLowerCase();
  if (c.includes('tv') || d.includes('tv') || d.includes('chromecast') || d.includes('fire')) {
    return <Tv className="w-4 h-4 text-sky-400" />;
  }
  if (c.includes('mobile') || c.includes('android') || c.includes('ios') || d.includes('phone')) {
    return <Smartphone className="w-4 h-4 text-emerald-400" />;
  }
  return <Laptop className="w-4 h-4 text-indigo-400" />;
}

export const ServerDashboardModal: React.FC<ServerDashboardModalProps> = ({
  session,
  isOpen,
  onClose,
}) => {
  const [activeTab, setActiveTab] = useState<TabKey>('sessions');
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [isScanning, setIsScanning] = useState<boolean>(false);
  const [scanMessage, setScanMessage] = useState<string | null>(null);

  // Server data state
  const [sessions, setSessions] = useState<ServerSessionInfo[]>([]);
  const [tasks, setTasks] = useState<ScheduledTaskInfo[]>([]);
  const [activityLogs, setActivityLogs] = useState<ActivityLogEntry[]>([]);
  const [systemInfo, setSystemInfo] = useState<ServerSystemInfo | null>(null);
  const [virtualFolders, setVirtualFolders] = useState<ServerVirtualFolder[]>([]);

  // Task operation in-progress tracking
  const [busyTaskId, setBusyTaskId] = useState<string | null>(null);
  const [taskFeedback, setTaskFeedback] = useState<{ id: string; message: string; isError?: boolean } | null>(null);
  const [lastUpdated, setLastUpdated] = useState<Date | null>(null);
  const isPollingRef = useRef<boolean>(false);

  const loadDashboardData = useCallback(async (quiet = false) => {
    if (!session || isPollingRef.current) return;
    isPollingRef.current = true;
    if (!quiet) setIsLoading(true);

    try {
      const [sessData, taskData, logData, sysData, foldData] = await Promise.all([
        fetchServerSessions(session),
        fetchScheduledTasks(session),
        fetchActivityLogs(session, 40),
        fetchServerSystemInfo(session),
        fetchServerVirtualFolders(session),
      ]);

      setSessions(sessData);
      setTasks(taskData);
      setActivityLogs(logData);
      setSystemInfo(sysData);
      setVirtualFolders(foldData);
      setLastUpdated(new Date());
    } catch (err) {
      console.error('Failed to load server dashboard data:', err);
    } finally {
      setIsLoading(false);
      isPollingRef.current = false;
    }
  }, [session]);

  // Initial load and sequential polling without request overlap
  useEffect(() => {
    if (!isOpen || !session) return;
    let timer: number;
    let isCancelled = false;

    const poll = async () => {
      if (isCancelled) return;
      await loadDashboardData(true);
      if (!isCancelled) {
        timer = window.setTimeout(poll, 5000);
      }
    };

    loadDashboardData(false).then(() => {
      if (!isCancelled) {
        timer = window.setTimeout(poll, 5000);
      }
    });

    return () => {
      isCancelled = true;
      clearTimeout(timer);
    };
  }, [isOpen, session, loadDashboardData]);

  // Scan media library action
  const handleTriggerScan = async () => {
    if (!session || isScanning) return;
    setIsScanning(true);
    setScanMessage('Scan initiated');

    try {
      const ok = await refreshLibraryScan(session);
      if (ok) {
        setScanMessage('Library scan running');
        setTimeout(() => loadDashboardData(true), 1000);
      } else {
        setScanMessage('Scan failed to trigger');
      }
    } catch (e) {
      setScanMessage('Error starting scan');
    } finally {
      setTimeout(() => {
        setIsScanning(false);
        setScanMessage(null);
      }, 3500);
    }
  };

  // Start or Stop specific scheduled task with confirmation & error feedback
  const handleToggleTask = async (task: ScheduledTaskInfo) => {
    if (!session || busyTaskId) return;

    if (task.state === 'Running') {
      const confirmStop = window.confirm(`Stop running scheduled task "${task.name}"?`);
      if (!confirmStop) return;
    }

    setBusyTaskId(task.id);
    setTaskFeedback({ id: task.id, message: task.state === 'Running' ? 'Stopping task...' : 'Starting task...' });

    try {
      if (task.state === 'Running') {
        await stopScheduledTask(session, task.id);
        setTaskFeedback({ id: task.id, message: 'Task stopped' });
      } else {
        await startScheduledTask(session, task.id);
        setTaskFeedback({ id: task.id, message: 'Task started' });
      }
      await loadDashboardData(true);
    } catch (err: any) {
      console.error('Failed to toggle task:', err);
      setTaskFeedback({ id: task.id, message: err?.message || 'Task operation failed', isError: true });
    } finally {
      setBusyTaskId(null);
      setTimeout(() => setTaskFeedback(null), 4000);
    }
  };

  // Escape key handler for accessible dialog closing
  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  const activePlayingSessions = sessions.filter(
    (s) => s.nowPlayingItem && s.playState && !s.playState.isPaused
  );
  const runningTasksCount = tasks.filter((t) => t.state === 'Running').length;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="dashboard-modal-title"
      className="fixed inset-0 z-[110] flex items-center justify-center p-4 sm:p-6 bg-black/85 backdrop-blur-md animate-in fade-in duration-150"
    >
      <div className="relative w-full max-w-4xl min-h-[460px] max-h-[85vh] flex flex-col rounded-2xl bg-[#0f0f14] border border-white/10 shadow-2xl overflow-hidden text-white">
        
        {/* Top Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/10 bg-[#14141c] shrink-0">
          <div className="flex items-center gap-3.5">
            <div className="w-10 h-10 rounded-xl bg-gradient-to-tr from-emerald-500/20 to-teal-500/10 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shadow-sm shrink-0">
              <Server className="w-5 h-5" />
            </div>
            <div className="flex flex-col justify-center">
              <div className="flex items-center gap-2.5">
                <h2 id="dashboard-modal-title" className="text-base font-bold text-white tracking-tight leading-none">
                  {systemInfo?.serverName || 'Jellyfin Server'}
                </h2>
                <span className="inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[10px] font-semibold bg-emerald-500/15 text-emerald-400 border border-emerald-500/25">
                  <span className="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />
                  Online
                </span>
                {systemInfo?.version && (
                  <span className="hidden sm:inline-block px-2 py-0.5 rounded text-[10px] font-mono text-zinc-400 bg-white/5 border border-white/10">
                    v{systemInfo.version}
                  </span>
                )}
                {lastUpdated && (
                  <span className="hidden md:inline-block text-[10px] text-zinc-500 font-mono">
                    • Refreshed {lastUpdated.toLocaleTimeString()}
                  </span>
                )}
              </div>
              <p className="text-xs text-zinc-400 mt-1">
                {sessions.length} connected device{sessions.length === 1 ? '' : 's'} •{' '}
                {activePlayingSessions.length} active playback
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {/* Quick Scan Library Button */}
            <button
              onClick={handleTriggerScan}
              disabled={isScanning}
              className={`h-9 flex items-center gap-2 px-3.5 rounded-xl text-xs font-semibold transition-all border shadow-sm ${
                isScanning
                  ? 'bg-emerald-500/20 text-emerald-300 border-emerald-500/30 cursor-wait'
                  : 'bg-white/5 hover:bg-emerald-500/15 text-zinc-200 hover:text-emerald-300 border-white/10 hover:border-emerald-500/30'
              }`}
              title="Trigger a full media library scan"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isScanning ? 'animate-spin text-emerald-400' : ''}`} />
              <span className="hidden sm:inline">
                {scanMessage ? scanMessage : 'Scan Library'}
              </span>
            </button>

            {/* Manual Refresh Button */}
            <button
              onClick={() => loadDashboardData(false)}
              className="w-9 h-9 flex items-center justify-center rounded-xl bg-white/5 hover:bg-white/10 text-zinc-400 hover:text-white transition-colors border border-white/5 cursor-pointer"
              title="Refresh Server Stats"
            >
              <RefreshCw className={`w-4 h-4 ${isLoading ? 'animate-spin' : ''}`} />
            </button>

            {/* Close Button */}
            <button
              onClick={onClose}
              className="w-9 h-9 flex items-center justify-center rounded-xl bg-white/5 hover:bg-white/10 text-zinc-400 hover:text-white transition-colors border border-white/5 cursor-pointer"
              title="Close"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Tab Navigation */}
        <div className="flex items-center gap-2 px-6 py-2.5 border-b border-white/10 bg-[#121218] shrink-0 text-xs font-medium">
          <button
            onClick={() => setActiveTab('sessions')}
            className={`flex items-center gap-2 px-3.5 py-1.5 rounded-xl transition-all cursor-pointer ${
              activeTab === 'sessions'
                ? 'bg-white/10 text-white font-semibold shadow-sm border border-white/10'
                : 'text-zinc-400 hover:text-zinc-200 hover:bg-white/5 border border-transparent'
            }`}
          >
            <Activity className="w-3.5 h-3.5 text-emerald-400" />
            <span>Active Sessions</span>
            <span className="px-1.5 py-0.5 rounded-full text-[10px] bg-white/10 text-zinc-300">
              {sessions.length}
            </span>
          </button>

          <button
            onClick={() => setActiveTab('tasks')}
            className={`flex items-center gap-2 px-3.5 py-1.5 rounded-xl transition-all cursor-pointer ${
              activeTab === 'tasks'
                ? 'bg-white/10 text-white font-semibold shadow-sm border border-white/10'
                : 'text-zinc-400 hover:text-zinc-200 hover:bg-white/5 border border-transparent'
            }`}
          >
            <Clock className="w-3.5 h-3.5 text-amber-400" />
            <span>Scheduled Tasks</span>
            {runningTasksCount > 0 && (
              <span className="px-1.5 py-0.5 rounded-full text-[10px] bg-amber-500/20 text-amber-300 font-bold animate-pulse">
                {runningTasksCount} running
              </span>
            )}
          </button>

          <button
            onClick={() => setActiveTab('activity')}
            className={`flex items-center gap-2 px-3.5 py-1.5 rounded-xl transition-all cursor-pointer ${
              activeTab === 'activity'
                ? 'bg-white/10 text-white font-semibold shadow-sm border border-white/10'
                : 'text-zinc-400 hover:text-zinc-200 hover:bg-white/5 border border-transparent'
            }`}
          >
            <Layers className="w-3.5 h-3.5 text-sky-400" />
            <span>Activity Log</span>
          </button>

          <button
            onClick={() => setActiveTab('system')}
            className={`flex items-center gap-2 px-3.5 py-1.5 rounded-xl transition-all cursor-pointer ${
              activeTab === 'system'
                ? 'bg-white/10 text-white font-semibold shadow-sm border border-white/10'
                : 'text-zinc-400 hover:text-zinc-200 hover:bg-white/5 border border-transparent'
            }`}
          >
            <Cpu className="w-3.5 h-3.5 text-purple-400" />
            <span>System & Storage</span>
          </button>
        </div>

        {/* Modal Scrollable Content */}
        <div className="flex-1 overflow-y-auto p-6 flex flex-col gap-6 no-scrollbar">
          
          {/* TAB 1: SESSIONS / ACTIVE DEVICES */}
          {activeTab === 'sessions' && (
            <div className="flex flex-col gap-5">
              <div className="flex items-center justify-between pb-1 border-b border-white/5">
                <div>
                  <h3 className="text-sm font-semibold text-white">Live Connected Devices</h3>
                  <p className="text-xs text-zinc-400 mt-0.5">
                    Real-time playback status, media streams, and device connections.
                  </p>
                </div>
                <div className="flex items-center gap-2.5 px-3 py-1.5 rounded-full bg-white/5 border border-white/10 text-[11px] text-zinc-300 font-medium">
                  <span className="flex items-center gap-1.5">
                    <span className="w-2 h-2 rounded-full bg-emerald-400" /> Direct Play
                  </span>
                  <span className="text-zinc-600">•</span>
                  <span className="flex items-center gap-1.5">
                    <span className="w-2 h-2 rounded-full bg-amber-400" /> Transcode
                  </span>
                </div>
              </div>

              {sessions.length === 0 ? (
                <div className="p-12 text-center rounded-2xl bg-white/[0.02] border border-white/5 text-zinc-500">
                  <Server className="w-8 h-8 mx-auto mb-2 opacity-40" />
                  <p className="text-sm">No active sessions reported by Jellyfin.</p>
                </div>
              ) : (
                <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                  {sessions.map((sess) => {
                    const isPlaying = sess.nowPlayingItem && sess.playState;
                    const isTranscoding = sess.transcodingInfo !== undefined || sess.playState?.playMethod === 'Transcode';
                    const runTimeTicks = sess.nowPlayingItem?.runTimeTicks || 0;
                    const posTicks = sess.playState?.positionTicks || 0;
                    const progressPercent = runTimeTicks > 0 ? Math.min(100, Math.round((posTicks / runTimeTicks) * 100)) : 0;
                    const itemImageUrl = sess.nowPlayingItem?.id && session
                      ? `${session.serverUrl}/Items/${sess.nowPlayingItem.id}/Images/Primary?maxWidth=200&api_key=${session.token}`
                      : null;

                    return (
                      <div
                        key={sess.id}
                        className={`rounded-2xl border p-4 sm:p-5 flex flex-col justify-between gap-4 transition-all ${
                          isPlaying
                            ? 'bg-[#151520] border-white/15 shadow-lg shadow-black/40'
                            : 'bg-[#13131a] border-white/10 hover:border-white/15'
                        }`}
                      >
                        {/* Device / User header */}
                        <div className="flex items-center justify-between gap-3">
                          <div className="flex items-center gap-3 min-w-0">
                            <div className="w-10 h-10 rounded-xl bg-white/5 border border-white/10 flex items-center justify-center shrink-0">
                              {getDeviceIcon(sess.client, sess.deviceName)}
                            </div>
                            <div className="min-w-0">
                              <h4 className="text-xs font-bold text-white truncate flex items-center gap-1.5">
                                <span>{sess.deviceName || sess.client || 'Unknown Client'}</span>
                                {sess.applicationVersion && (
                                  <span className="text-[10px] text-zinc-400 font-mono font-normal">
                                    v{sess.applicationVersion}
                                  </span>
                                )}
                              </h4>
                              <p className="text-[11px] text-zinc-400 truncate mt-0.5">
                                User: <span className="text-zinc-200 font-medium">{sess.userName || 'Guest'}</span>
                                {sess.remoteEndPoint ? ` • ${sess.remoteEndPoint}` : ''}
                              </p>
                            </div>
                          </div>

                          {/* Status Badge */}
                          {isPlaying ? (
                            <span
                              className={`px-2.5 py-1 rounded-full text-[10px] font-semibold flex items-center gap-1.5 shrink-0 border ${
                                isTranscoding
                                  ? 'bg-amber-500/15 text-amber-300 border-amber-500/30'
                                  : 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
                              }`}
                            >
                              <span className={`w-1.5 h-1.5 rounded-full ${isTranscoding ? 'bg-amber-400' : 'bg-emerald-400'} animate-pulse`} />
                              {sess.playState?.isPaused ? 'Paused' : isTranscoding ? 'Transcoding' : 'Direct Play'}
                            </span>
                          ) : (
                            <span className="px-2.5 py-0.5 rounded-full text-[10px] font-medium bg-white/5 text-zinc-400 border border-white/10 shrink-0">
                              Idle
                            </span>
                          )}
                        </div>

                        {/* Now Playing Item details or Standby */}
                        {isPlaying && sess.nowPlayingItem ? (
                          <div className="p-3.5 rounded-xl bg-black/40 border border-white/5 flex gap-3">
                            {itemImageUrl ? (
                              <img
                                src={itemImageUrl}
                                alt={sess.nowPlayingItem.name}
                                className="w-12 h-16 rounded-lg object-cover bg-black/40 shrink-0 border border-white/10"
                                onError={(e) => {
                                  (e.target as HTMLElement).style.display = 'none';
                                }}
                              />
                            ) : (
                              <div className="w-12 h-16 rounded-lg bg-white/5 border border-white/10 flex items-center justify-center shrink-0">
                                <Tv className="w-5 h-5 text-zinc-500" />
                              </div>
                            )}

                            <div className="flex-1 min-w-0 flex flex-col justify-between py-0.5">
                              <div>
                                <div className="text-xs font-bold text-white truncate">
                                  {sess.nowPlayingItem.seriesName
                                    ? `${sess.nowPlayingItem.seriesName} • `
                                    : ''}
                                  {sess.nowPlayingItem.name}
                                </div>
                                <div className="text-[10px] text-zinc-400 flex items-center gap-2 mt-0.5">
                                  <span>{sess.nowPlayingItem.type}</span>
                                  {sess.playState?.playMethod && (
                                    <span className="text-zinc-300 font-mono font-medium">
                                      [{sess.playState.playMethod}]
                                    </span>
                                  )}
                                </div>
                              </div>

                              {/* Progress bar */}
                              <div className="flex flex-col gap-1 mt-2">
                                <div className="w-full h-1.5 rounded-full bg-white/10 overflow-hidden">
                                  <div
                                    className={`h-full rounded-full transition-all duration-300 ${
                                      isTranscoding ? 'bg-amber-400' : 'bg-emerald-400'
                                    }`}
                                    style={{ width: `${progressPercent}%` }}
                                  />
                                </div>
                                <div className="flex items-center justify-between text-[10px] font-mono text-zinc-400">
                                  <span>{formatTicksToTime(posTicks)}</span>
                                  <span>{formatTicksToTime(runTimeTicks)}</span>
                                </div>
                              </div>
                            </div>
                          </div>
                        ) : (
                          <div className="py-2.5 px-3.5 rounded-xl bg-black/25 border border-white/5 text-[11px] text-zinc-400 flex items-center gap-2">
                            <span className="w-1.5 h-1.5 rounded-full bg-zinc-500" />
                            <span>Connected and standby.</span>
                          </div>
                        )}

                        {/* Transcode explanation if present */}
                        {isTranscoding && sess.transcodingInfo && (
                          <div className="text-[10px] text-amber-300/80 bg-amber-500/10 rounded-lg px-3 py-1.5 border border-amber-500/20 font-mono flex items-center justify-between">
                            <span>
                              {sess.transcodingInfo.videoCodec?.toUpperCase()} → {sess.transcodingInfo.container}
                            </span>
                            {sess.transcodingInfo.transcodeReasons && sess.transcodingInfo.transcodeReasons.length > 0 && (
                              <span className="truncate max-w-[200px]" title={sess.transcodingInfo.transcodeReasons.join(', ')}>
                                Reason: {sess.transcodingInfo.transcodeReasons[0]}
                              </span>
                            )}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* TAB 2: SCHEDULED TASKS */}
          {activeTab === 'tasks' && (
            <div className="flex flex-col gap-5">
              <div className="flex items-center justify-between pb-1 border-b border-white/5">
                <div>
                  <h3 className="text-sm font-semibold text-white">Server Scheduled Tasks</h3>
                  <p className="text-xs text-zinc-400 mt-0.5">
                    Control library maintenance, metadata scrapers, and automated background jobs.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  {taskFeedback && (
                    <span
                      className={`px-2.5 py-1 rounded-full text-[11px] font-semibold border animate-in fade-in duration-150 ${
                        taskFeedback.isError
                          ? 'bg-rose-500/15 border-rose-500/30 text-rose-300'
                          : 'bg-emerald-500/15 border-emerald-500/30 text-emerald-300'
                      }`}
                    >
                      {taskFeedback.message}
                    </span>
                  )}
                  <div className="text-xs text-zinc-400 font-mono">
                    {tasks.length} tasks registered
                  </div>
                </div>
              </div>

              <div className="grid grid-cols-1 gap-2.5">
                {tasks.map((task) => {
                  const isRunning = task.state === 'Running';
                  const isBusy = busyTaskId === task.id;
                  const progress = task.currentProgressPercentage ?? 0;

                  return (
                    <div
                      key={task.id}
                      className={`p-4 rounded-xl border flex flex-col sm:flex-row sm:items-center justify-between gap-3.5 transition-colors ${
                        isRunning
                          ? 'bg-amber-500/[0.06] border-amber-500/30 shadow-md'
                          : 'bg-[#14141c] border-white/5 hover:border-white/10'
                      }`}
                    >
                      <div className="flex-1 min-w-0">
                        <div className="flex items-center gap-2.5">
                          <h4 className="text-xs font-bold text-white truncate">{task.name}</h4>
                          <span className="px-2 py-0.5 rounded text-[10px] font-medium bg-white/5 text-zinc-400 border border-white/5">
                            {task.category || 'General'}
                          </span>
                          {isRunning && (
                            <span className="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-amber-500/20 text-amber-300 border border-amber-500/30 flex items-center gap-1.5 animate-pulse">
                              <span className="w-1.5 h-1.5 rounded-full bg-amber-400" />
                              Running ({progress.toFixed(0)}%)
                            </span>
                          )}
                        </div>

                        {task.description && (
                          <p className="text-[11px] text-zinc-400 mt-1 line-clamp-1">{task.description}</p>
                        )}

                        {/* Progress Bar for running tasks */}
                        {isRunning && (
                          <div className="mt-2.5 max-w-md">
                            <div className="w-full h-1.5 rounded-full bg-white/10 overflow-hidden">
                              <div
                                className="h-full bg-amber-400 rounded-full transition-all duration-300"
                                style={{ width: `${progress}%` }}
                              />
                            </div>
                          </div>
                        )}

                        {/* Last execution result */}
                        {!isRunning && task.lastExecutionResult && (
                          <div className="flex items-center gap-2 mt-1.5 text-[10px] font-mono text-zinc-500">
                            <span>Status: {task.lastExecutionResult.status}</span>
                            {task.lastExecutionResult.endTimeUtc && (
                              <span>• Completed {formatRelativeTime(task.lastExecutionResult.endTimeUtc)}</span>
                            )}
                          </div>
                        )}
                      </div>

                      {/* Run / Stop action button */}
                      <button
                        onClick={() => handleToggleTask(task)}
                        disabled={isBusy}
                        className={`flex items-center justify-center gap-2 px-3.5 py-1.5 rounded-xl text-xs font-semibold transition-all shrink-0 border cursor-pointer ${
                          isRunning
                            ? 'bg-rose-500/15 hover:bg-rose-500/25 text-rose-300 border-rose-500/30'
                            : 'bg-white/5 hover:bg-white/15 text-zinc-200 hover:text-white border-white/10'
                        } ${isBusy ? 'opacity-50 cursor-wait' : ''}`}
                        title={isRunning ? 'Stop task' : 'Run task now'}
                      >
                        {isBusy ? (
                          <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                        ) : isRunning ? (
                          <>
                            <Square className="w-3.5 h-3.5 fill-current text-rose-400" />
                            <span>Stop</span>
                          </>
                        ) : (
                          <>
                            <Play className="w-3.5 h-3.5 fill-current text-emerald-400" />
                            <span>Run</span>
                          </>
                        )}
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB 3: ACTIVITY LOG */}
          {activeTab === 'activity' && (
            <div className="flex flex-col gap-5">
              <div className="flex items-center justify-between pb-1 border-b border-white/5">
                <div>
                  <h3 className="text-sm font-semibold text-white">Server Activity Stream</h3>
                  <p className="text-xs text-zinc-400 mt-0.5">
                    Audit log of user logins, task executions, and server events.
                  </p>
                </div>
                <div className="text-xs text-zinc-400 font-mono">
                  Showing latest {activityLogs.length} events
                </div>
              </div>

              {activityLogs.length === 0 ? (
                <div className="p-12 text-center rounded-2xl bg-white/[0.02] border border-white/5 text-zinc-500">
                  <Activity className="w-8 h-8 mx-auto mb-2 opacity-40" />
                  <p className="text-sm">No activity events recorded.</p>
                </div>
              ) : (
                <div className="flex flex-col rounded-xl border border-white/10 bg-[#121218] overflow-hidden divide-y divide-white/5 text-xs">
                  {activityLogs.map((entry) => {
                    const isWarn = entry.severity === 'Warning';
                    const isErr = entry.severity === 'Error';

                    return (
                      <div
                        key={entry.id}
                        className="px-4 py-3 flex items-start gap-3 hover:bg-white/[0.02] transition-colors"
                      >
                        <div className="mt-0.5">
                          {isErr ? (
                            <AlertCircle className="w-4 h-4 text-rose-400" />
                          ) : isWarn ? (
                            <AlertCircle className="w-4 h-4 text-amber-400" />
                          ) : (
                            <CheckCircle2 className="w-4 h-4 text-emerald-400" />
                          )}
                        </div>

                        <div className="flex-1 min-w-0">
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-semibold text-white truncate">{entry.name}</span>
                            <span className="text-[10px] font-mono text-zinc-400 shrink-0">
                              {formatRelativeTime(entry.date)}
                            </span>
                          </div>

                          {(entry.overview || entry.shortOverview) && (
                            <p className="text-[11px] text-zinc-400 mt-0.5 break-words">
                              {entry.overview || entry.shortOverview}
                            </p>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* TAB 4: SYSTEM & STORAGE */}
          {activeTab === 'system' && (
            <div className="flex flex-col gap-6">
              {/* Host Machine Specifications */}
              <div className="flex flex-col gap-3">
                <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                  <Cpu className="w-4 h-4 text-purple-400" />
                  <span>Host Environment</span>
                </h3>

                <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                  <div className="p-3.5 rounded-xl bg-[#14141c] border border-white/5 flex flex-col gap-1">
                    <span className="text-[10px] uppercase tracking-wider text-zinc-400">Server Name</span>
                    <span className="text-xs font-bold text-white truncate">{systemInfo?.serverName || 'Jellyfin'}</span>
                  </div>

                  <div className="p-3.5 rounded-xl bg-[#14141c] border border-white/5 flex flex-col gap-1">
                    <span className="text-[10px] uppercase tracking-wider text-zinc-400">Version</span>
                    <span className="text-xs font-mono font-bold text-emerald-400">{systemInfo?.version || 'Unknown'}</span>
                  </div>

                  <div className="p-3.5 rounded-xl bg-[#14141c] border border-white/5 flex flex-col gap-1">
                    <span className="text-[10px] uppercase tracking-wider text-zinc-400">Operating System</span>
                    <span className="text-xs font-bold text-white truncate">{systemInfo?.operatingSystem || 'Linux / Unix'}</span>
                  </div>

                  <div className="p-3.5 rounded-xl bg-[#14141c] border border-white/5 flex flex-col gap-1">
                    <span className="text-[10px] uppercase tracking-wider text-zinc-400">Architecture</span>
                    <span className="text-xs font-mono font-bold text-zinc-300">{systemInfo?.architecture || 'X64'}</span>
                  </div>
                </div>
              </div>

              {/* Virtual Folders & Physical Storage Paths */}
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between">
                  <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                    <FolderTree className="w-4 h-4 text-emerald-400" />
                    <span>Media Libraries & Disk Locations</span>
                  </h3>
                  <span className="text-xs text-zinc-400">{virtualFolders.length} Libraries</span>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                  {virtualFolders.map((folder, idx) => (
                    <div
                      key={idx}
                      className="p-4 rounded-xl bg-[#14141c] border border-white/5 flex flex-col gap-2"
                    >
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-bold text-white flex items-center gap-2">
                          <HardDrive className="w-3.5 h-3.5 text-zinc-400" />
                          <span>{folder.name}</span>
                        </span>
                        {folder.collectionType && (
                          <span className="px-2 py-0.5 rounded text-[10px] font-mono text-zinc-400 bg-white/5 border border-white/10 uppercase">
                            {folder.collectionType}
                          </span>
                        )}
                      </div>

                      <div className="flex flex-col gap-1 mt-1">
                        {folder.locations.map((loc, lIdx) => (
                          <div
                            key={lIdx}
                            className="px-2.5 py-1.5 rounded-lg bg-black/40 border border-white/5 text-[11px] font-mono text-zinc-300 truncate"
                            title={loc}
                          >
                            {loc}
                          </div>
                        ))}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

        </div>

        {/* Footer */}
        <div className="flex items-center justify-between px-6 py-3.5 border-t border-white/10 bg-[#14141c] shrink-0 text-xs text-zinc-400">
          <div className="flex items-center gap-2">
            <span className="w-2 h-2 rounded-full bg-emerald-400" />
            <span className="font-mono text-zinc-300">Connected to {session?.serverUrl}</span>
          </div>

          <button
            onClick={onClose}
            className="h-9 px-5 rounded-xl bg-white/10 hover:bg-white/15 text-white font-semibold transition-all active:scale-95 cursor-pointer border border-white/10"
          >
            Done
          </button>
        </div>

      </div>
    </div>
  );
};
