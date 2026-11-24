import {
  MediaItem,
  LibraryView,
  MediaSourceItem,
  MediaStreamTrack,
  CastMember,
  SeasonItem,
  UserMediaPreferences,
  MpvEngineSettings,
  ItemImageInfo,
  RemoteImageInfo,
  RemoteImagesResult,
  ServerSessionInfo,
  ScheduledTaskInfo,
  ActivityLogEntry,
  ServerSystemInfo,
  ServerVirtualFolder,
} from '../types/media';
import { invoke, isTauri } from '@tauri-apps/api/core';

export interface JellyfinSession {
  serverUrl: string;
  userId: string;
  username: string;
  token: string;
  serverName?: string;
  serverId?: string;
  primaryImageTag?: string;
}

export interface JellyfinPublicUser {
  id: string;
  name: string;
  primaryImageTag?: string;
  hasPassword?: boolean;
  serverId?: string;
}

export interface JellyfinServer {
  id: string;
  name: string;
  url: string;
  version?: string;
  lastConnected?: string;
  lastUserId?: string;
  lastUsername?: string;
}

const AUTH_STORAGE_KEY = 'crustyfin_jellyfin_session';
const SAVED_SESSIONS_KEY = 'crustyfin_saved_sessions';
const SAVED_SERVERS_KEY = 'crustyfin_saved_servers';

export function normalizeServerUrl(rawUrl: string): string {
  let url = (rawUrl || '').trim();
  if (!url) return '';
  if (!/^https?:\/\//i.test(url)) {
    url = `http://${url}`;
  }
  return url.replace(/\/+$/, '');
}

export function getUserAvatarUrl(serverUrl: string, userId: string, tag?: string, token?: string): string {
  const clean = normalizeServerUrl(serverUrl);
  let url = `${clean}/Users/${userId}/Images/Primary?quality=90`;
  if (tag) url += `&tag=${tag}`;
  if (token) url += `&api_key=${token}`;
  return url;
}

export function getStoredSession(): JellyfinSession | null {
  try {
    const raw = localStorage.getItem(AUTH_STORAGE_KEY);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

export function getSavedServers(): JellyfinServer[] {
  try {
    const raw = localStorage.getItem(SAVED_SERVERS_KEY);
    const list: JellyfinServer[] = raw ? JSON.parse(raw) : [];
    if (list.length > 0) return list;

    // Check if we have an active stored session to seed initial server
    const current = getStoredSession();
    if (current && current.serverUrl) {
      const initial: JellyfinServer = {
        id: current.serverId || 'server-1',
        name: current.serverName || 'Jellyfin Server',
        url: normalizeServerUrl(current.serverUrl),
        lastConnected: new Date().toISOString(),
        lastUserId: current.userId,
        lastUsername: current.username,
      };
      localStorage.setItem(SAVED_SERVERS_KEY, JSON.stringify([initial]));
      return [initial];
    }

    // Return empty list if no servers saved
    return [];
  } catch {
    return [];
  }
}

export function saveServer(server: JellyfinServer) {
  try {
    const cleanUrl = normalizeServerUrl(server.url);
    if (!cleanUrl) return;
    const servers = getSavedServers();
    const existingIdx = servers.findIndex(
      (s) => s.id === server.id || normalizeServerUrl(s.url).toLowerCase() === cleanUrl.toLowerCase()
    );

    const updated: JellyfinServer = {
      ...server,
      url: cleanUrl,
      id: server.id || (existingIdx >= 0 ? servers[existingIdx].id : `srv-${Date.now()}`),
      name: server.name || 'Jellyfin Server',
    };

    if (existingIdx >= 0) {
      servers[existingIdx] = { ...servers[existingIdx], ...updated };
    } else {
      servers.push(updated);
    }
    localStorage.setItem(SAVED_SERVERS_KEY, JSON.stringify(servers));
  } catch (e) {
    console.error('Failed to save server', e);
  }
}

export function updateServer(serverIdOrUrl: string, updates: Partial<JellyfinServer>) {
  try {
    const servers = getSavedServers();
    const idx = servers.findIndex(
      (s) =>
        s.id === serverIdOrUrl ||
        normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(serverIdOrUrl).toLowerCase()
    );
    if (idx >= 0) {
      servers[idx] = { ...servers[idx], ...updates };
      if (updates.url) {
        servers[idx].url = normalizeServerUrl(updates.url);
      }
      localStorage.setItem(SAVED_SERVERS_KEY, JSON.stringify(servers));
    }
  } catch (e) {
    console.error('Failed to update server', e);
  }
}

export function removeServer(serverIdOrUrl: string) {
  try {
    const servers = getSavedServers();
    const target = servers.find(
      (s) =>
        s.id === serverIdOrUrl ||
        normalizeServerUrl(s.url).toLowerCase() === normalizeServerUrl(serverIdOrUrl).toLowerCase()
    );
    const filtered = servers.filter(
      (s) =>
        s.id !== serverIdOrUrl &&
        normalizeServerUrl(s.url).toLowerCase() !== normalizeServerUrl(serverIdOrUrl).toLowerCase()
    );
    localStorage.setItem(SAVED_SERVERS_KEY, JSON.stringify(filtered));

    if (target) {
      removeAllSavedSessionsForServer(target.url);
    }

    const current = getStoredSession();
    if (
      current &&
      target &&
      normalizeServerUrl(current.serverUrl).toLowerCase() === normalizeServerUrl(target.url).toLowerCase()
    ) {
      clearSession();
    }
  } catch (e) {
    console.error('Failed to remove server', e);
  }
}

export function getScopedSessionKey(serverUrl: string, userIdOrName: string): string {
  const clean = normalizeServerUrl(serverUrl).toLowerCase();
  return `${clean}::${userIdOrName.toLowerCase()}`;
}

export function getSavedSessions(): Record<string, JellyfinSession> {
  try {
    const raw = localStorage.getItem(SAVED_SESSIONS_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

export function getSavedSessionsForServer(serverUrl: string): Record<string, JellyfinSession> {
  const all = getSavedSessions();
  const cleanUrl = normalizeServerUrl(serverUrl).toLowerCase();
  const result: Record<string, JellyfinSession> = {};

  for (const [key, sess] of Object.entries(all)) {
    if (!sess) continue;
    const sessUrl = normalizeServerUrl(sess.serverUrl || '').toLowerCase();
    if (sessUrl === cleanUrl) {
      if (sess.userId) result[sess.userId] = sess;
      if (sess.username) result[sess.username.toLowerCase()] = sess;
    }
  }
  return result;
}

export function saveSessionForUser(session: JellyfinSession) {
  try {
    const all = getSavedSessions();
    const cleanUrl = normalizeServerUrl(session.serverUrl);

    // Save legacy global keys
    if (session.userId) all[session.userId] = session;
    if (session.username) all[session.username.toLowerCase()] = session;

    // Save server-scoped keys
    if (session.userId) all[getScopedSessionKey(cleanUrl, session.userId)] = session;
    if (session.username) all[getScopedSessionKey(cleanUrl, session.username)] = session;

    localStorage.setItem(SAVED_SESSIONS_KEY, JSON.stringify(all));

    // Update server in saved servers list
    const existingServer = getSavedServers().find(
      (s) => normalizeServerUrl(s.url).toLowerCase() === cleanUrl.toLowerCase()
    );
    saveServer({
      id: session.serverId || existingServer?.id || `srv-${cleanUrl.replace(/[^a-zA-Z0-9]/g, '_')}`,
      name: session.serverName || existingServer?.name || 'Jellyfin Server',
      url: cleanUrl,
      lastConnected: new Date().toISOString(),
      lastUserId: session.userId,
      lastUsername: session.username,
    });
  } catch (e) {
    console.error('Failed to save user session map', e);
  }
}

export function saveSession(session: JellyfinSession) {
  try {
    localStorage.setItem(AUTH_STORAGE_KEY, JSON.stringify(session));
    saveSessionForUser(session);
  } catch (e) {
    console.error('Failed to save session', e);
  }
}

export function clearSession(clearAllSaved = false) {
  try {
    const current = getStoredSession();
    localStorage.removeItem(AUTH_STORAGE_KEY);
    if (clearAllSaved && current) {
      if (current.userId) removeSavedSession(current.userId, current.serverUrl);
      if (current.username) removeSavedSession(current.username, current.serverUrl);
    }
    if (isTauri()) {
      invoke('clear_native_session', { userId: current?.userId || null }).catch((e) =>
        console.warn('Failed to clear native session cache:', e)
      );
    }
  } catch (e) {
    console.error('Failed to clear session', e);
  }
}

export function removeSavedSession(userIdOrName: string, serverUrl?: string) {
  try {
    const all = getSavedSessions();
    delete all[userIdOrName];
    delete all[userIdOrName.toLowerCase()];

    if (serverUrl) {
      delete all[getScopedSessionKey(serverUrl, userIdOrName)];
    } else {
      for (const k of Object.keys(all)) {
        if (k.endsWith(`::${userIdOrName.toLowerCase()}`)) {
          delete all[k];
        }
      }
    }

    localStorage.setItem(SAVED_SESSIONS_KEY, JSON.stringify(all));

    const current = getStoredSession();
    if (
      current &&
      (current.userId === userIdOrName ||
        current.username.toLowerCase() === userIdOrName.toLowerCase()) &&
      (!serverUrl || normalizeServerUrl(current.serverUrl).toLowerCase() === normalizeServerUrl(serverUrl).toLowerCase())
    ) {
      clearSession();
    }
  } catch (e) {
    console.error('Failed to remove saved session', e);
  }
}

export function removeAllSavedSessionsForServer(serverUrl: string) {
  try {
    const all = getSavedSessions();
    const cleanUrl = normalizeServerUrl(serverUrl).toLowerCase();
    for (const [key, sess] of Object.entries(all)) {
      if (sess && normalizeServerUrl(sess.serverUrl || '').toLowerCase() === cleanUrl) {
        delete all[key];
      }
    }
    localStorage.setItem(SAVED_SESSIONS_KEY, JSON.stringify(all));
  } catch (e) {
    console.error('Failed to remove all sessions for server', e);
  }
}

export async function validateSessionToken(serverUrl: string, token: string): Promise<boolean> {
  if (!token) return false;
  try {
    const cleanUrl = normalizeServerUrl(serverUrl);
    const h = authHeader(token);
    const res = await fetch(`${cleanUrl}/Users/Me`, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': token,
      },
    });
    return res.status === 200;
  } catch {
    return false;
  }
}

export async function checkServerStatus(serverUrl: string): Promise<{
  online: boolean;
  serverName?: string;
  version?: string;
  serverId?: string;
  pingMs?: number;
  error?: string;
}> {
  const cleanUrl = normalizeServerUrl(serverUrl);
  if (!cleanUrl) return { online: false, error: 'Empty URL' };

  const start = performance.now();
  try {
    const info = await testServerConnection(cleanUrl);
    const pingMs = Math.round(performance.now() - start);
    return {
      online: true,
      serverName: info.serverName,
      version: info.version,
      serverId: info.serverId,
      pingMs,
    };
  } catch (err: any) {
    return {
      online: false,
      error: err?.message || 'Unreachable',
    };
  }
}

function authHeader(token?: string) {
  const parts = [
    'MediaBrowser Client="CrustyFin"',
    'Device="Windows Desktop"',
    'DeviceId="crustyfin-win-01"',
    'Version="0.1.0"',
  ];
  if (token) {
    parts.push(`Token="${token}"`);
  }
  return parts.join(', ');
}

export async function testServerConnection(serverUrl: string): Promise<{ serverName: string; version: string; serverId?: string }> {
  const cleanUrl = normalizeServerUrl(serverUrl);

  if (isTauri()) {
    try {
      const res: any = await invoke('test_jellyfin_server', { serverUrl: cleanUrl });
      return {
        serverName: res.ServerName || 'Jellyfin Server',
        version: res.Version || 'Unknown',
        serverId: res.Id || res.id || '',
      };
    } catch (e: any) {
      console.warn('Tauri invoke failed, falling back to fetch:', e);
    }
  }

  const url = `${cleanUrl}/System/Info/Public`;
  const h = authHeader();
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });
  if (!res.ok) {
    throw new Error(`Server returned HTTP ${res.status}: ${res.statusText}`);
  }
  const data = await res.json();
  return {
    serverName: data.ServerName || 'Jellyfin Server',
    version: data.Version || 'Unknown',
    serverId: data.Id || data.id || '',
  };
}

export async function authenticateJellyfin(
  serverUrl: string,
  username: string,
  password: string
): Promise<JellyfinSession> {
  const cleanUrl = normalizeServerUrl(serverUrl);
  const existingServer = getSavedServers().find(
    (s) => normalizeServerUrl(s.url).toLowerCase() === cleanUrl.toLowerCase()
  );

  if (isTauri()) {
    try {
      const auth: any = await invoke('login_jellyfin', {
        serverUrl: cleanUrl,
        username,
        password,
      });
      const user = auth.User || auth.user || {};
      const resolvedServerName = existingServer?.name || auth.ServerName || 'Jellyfin Server';
      const resolvedServerId = auth.ServerId || auth.server_id || '';
      return {
        serverUrl: cleanUrl,
        userId: user.Id || user.id || '',
        username: user.Name || user.name || username,
        token: auth.AccessToken || auth.access_token || '',
        serverName: resolvedServerName,
        serverId: resolvedServerId,
        primaryImageTag: user.PrimaryImageTag || user.primary_image_tag || undefined,
      };
    } catch (e: any) {
      console.error('Tauri native auth error:', e);
      throw new Error(typeof e === 'string' ? e : e?.message || 'Authentication failed');
    }
  }

  const url = `${cleanUrl}/Users/AuthenticateByName`;
  const h = authHeader();

  const res = await fetch(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
    body: JSON.stringify({
      Username: username,
      Pw: password,
    }),
  });

  if (!res.ok) {
    const errText = await res.text().catch(() => '');
    throw new Error(errText || 'Invalid username or password.');
  }

  const data = await res.json();
  const resolvedServerName = existingServer?.name || data.ServerName || 'Jellyfin Server';
  const resolvedServerId = data.ServerId || '';
  return {
    serverUrl: cleanUrl,
    userId: data.User.Id,
    username: data.User.Name,
    token: data.AccessToken,
    serverName: resolvedServerName,
    serverId: resolvedServerId,
    primaryImageTag: data.User.PrimaryImageTag || undefined,
  };
}

export async function fetchPublicUsers(serverUrl: string): Promise<JellyfinPublicUser[]> {
  const cleanUrl = normalizeServerUrl(serverUrl);

  if (isTauri()) {
    try {
      const users: any[] = await invoke('fetch_public_users', { serverUrl: cleanUrl });
      if (Array.isArray(users) && users.length > 0) {
        return users.map((u) => ({
          id: u.Id || u.id,
          name: u.Name || u.name,
          primaryImageTag: u.PrimaryImageTag || u.primary_image_tag || undefined,
          hasPassword: u.HasPassword ?? u.has_password ?? true,
          serverId: u.ServerId || u.server_id,
        }));
      }
    } catch (e) {
      console.warn('Tauri fetch_public_users failed, using fetch fallback:', e);
    }
  }

  const url = `${cleanUrl}/Users/Public`;
  const h = authHeader();
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) {
    throw new Error(`Failed to load users from ${cleanUrl} (${res.status})`);
  }

  const users: any[] = await res.json();
  return users.map((u) => ({
    id: u.Id || u.id,
    name: u.Name || u.name,
    primaryImageTag: u.PrimaryImageTag || u.primary_image_tag || undefined,
    hasPassword: u.HasPassword ?? true,
    serverId: u.ServerId,
  }));
}

export async function fetchUserViews(session: JellyfinSession): Promise<LibraryView[]> {
  if (isTauri()) {
    try {
      const views: any[] = await invoke('fetch_user_views', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        token: session.token,
      });
      if (Array.isArray(views) && views.length > 0) {
        return views.map((v) => ({
          id: v.Id || v.id,
          name: v.Name || v.name,
          collectionType: v.CollectionType || v.collection_type,
        }));
      }
    } catch (e) {
      console.warn('Tauri fetch_user_views failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Users/${session.userId}/Views`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((v: any) => ({
    id: v.Id,
    name: v.Name,
    collectionType: v.CollectionType,
  }));
}

export async function fetchUserResumeItems(session: JellyfinSession): Promise<MediaItem[]> {
  const filterResume = (list: any[]) => {
    const seen = new Set<string>();
    return list.filter((raw: any) => {
      const id = raw.Id || raw.id;
      const type = raw.Type || raw.item_type || raw.type;
      if (!id || seen.has(id)) return false;
      seen.add(id);
      // Resume shelf should only show playable Videos (Movies and Episodes), never Season or Series containers
      if (type === 'Series' || type === 'Season') return false;
      return true;
    });
  };

  if (isTauri()) {
    try {
      const items: any[] = await invoke('fetch_resume_items', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        token: session.token,
      });
      if (Array.isArray(items)) {
        return filterResume(items).map((item) => mapJellyfinItemToMedia(item, session));
      }
    } catch (e) {
      console.warn('Tauri fetch_resume_items failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Users/${session.userId}/Items/Resume?Limit=12&MediaTypes=Video&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,PrimaryImageAspectRatio,ParentThumbItemId,ParentThumbImageTag,SeriesThumbImageTag`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return filterResume(data.Items || []).map((item: any) => mapJellyfinItemToMedia(item, session));
}

export async function fetchUserNextUpItems(session: JellyfinSession): Promise<MediaItem[]> {
  if (isTauri()) {
    try {
      const items: any[] = await invoke('fetch_nextup_items', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        token: session.token,
      });
      if (Array.isArray(items)) {
        return items.map((item) => mapJellyfinItemToMedia(item, session));
      }
    } catch (e) {
      console.warn('Tauri fetch_nextup_items failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Shows/NextUp?userId=${session.userId}&Limit=12&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((item: any) => mapJellyfinItemToMedia(item, session));
}

export async function fetchUserRecentlyAddedItems(
  session: JellyfinSession,
  limit = 24,
  itemType: 'Movie' | 'Series' | 'all' = 'all'
): Promise<MediaItem[]> {
  const collectionType =
    itemType === 'Movie'
      ? 'recently_added_movies'
      : itemType === 'Series'
      ? 'recently_added_shows'
      : 'recently_added';

  if (isTauri()) {
    try {
      const items: any[] = await invoke('fetch_library_items', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        token: session.token,
        parentId: null,
        collectionType,
        limit,
      });
      if (Array.isArray(items) && items.length > 0) {
        return items.map((item) => mapJellyfinItemToMedia(item, session));
      }
    } catch (e) {
      console.warn(`Tauri fetch_library_items ${collectionType} failed, using fallback:`, e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const includeTypes =
    itemType === 'Movie' ? 'Movie' : itemType === 'Series' ? 'Series' : 'Movie,Series';
  const query = `Recursive=true&Limit=${limit}&IncludeItemTypes=${includeTypes}&SortBy=DateCreated&SortOrder=Descending&Fields=Overview,Genres,MediaStreams,MediaSources,UserData,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating,DateCreated`;
  const url = `${cleanUrl}/Users/${session.userId}/Items?${query}`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((item: any) => mapJellyfinItemToMedia(item, session));
}

export async function fetchUserLibraryItems(
  session: JellyfinSession,
  parentId?: string,
  collectionType?: string,
  limit = 500
): Promise<MediaItem[]> {
  const cleanPid = parentId ? parentId.replace(/-/g, '') : undefined;
  const validParentId = cleanPid && cleanPid.length === 32 && /^[0-9a-fA-F]+$/.test(cleanPid) ? cleanPid : undefined;

  if (isTauri()) {
    try {
      const items: any[] = await invoke('fetch_library_items', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        token: session.token,
        parentId: validParentId || null,
        collectionType: collectionType || null,
        limit,
      });
      if (Array.isArray(items)) {
        return items.map((item) => mapJellyfinItemToMedia(item, session));
      }
    } catch (e) {
      console.warn('Tauri fetch_library_items failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  let query = `Recursive=true&Limit=${limit}&Fields=Overview,Genres,MediaStreams,MediaSources,UserData,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating`;

  if (validParentId) {
    query += `&ParentId=${validParentId}`;
  }

  if (collectionType === 'tvshows') {
    query += `&IncludeItemTypes=Series&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'movies') {
    query += `&IncludeItemTypes=Movie&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'music') {
    query += `&IncludeItemTypes=MusicAlbum&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'music_songs' || collectionType === 'songs') {
    query += `&IncludeItemTypes=Audio&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'music_artists' || collectionType === 'artists') {
    query += `&IncludeItemTypes=MusicArtist&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'playlists') {
    query += `&IncludeItemTypes=Playlist&SortBy=SortName&SortOrder=Ascending`;
  } else if (collectionType === 'collections') {
    query += `&IncludeItemTypes=BoxSet&SortBy=SortName&SortOrder=Ascending`;
  } else {
    query += `&IncludeItemTypes=Movie,Series&SortBy=DateCreated,SortName&SortOrder=Descending`;
  }

  const url = `${cleanUrl}/Users/${session.userId}/Items?${query}`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((item: any) => mapJellyfinItemToMedia(item, session));
}

export interface MusicArtist {
  id: string;
  name: string;
  posterUrl: string;
  albumCount?: number;
  songCount?: number;
}

export async function fetchMusicArtists(
  session: JellyfinSession,
  parentId?: string,
  isAlbumArtist = false
): Promise<MusicArtist[]> {
  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const endpoint = isAlbumArtist ? 'AlbumArtists' : 'Artists';
  const cleanPid = parentId ? parentId.replace(/-/g, '') : undefined;

  if (isTauri()) {
    try {
      const artists: any[] = await invoke('fetch_music_artists', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        parentId: cleanPid || null,
        isAlbumArtist,
        token: session.token,
      });
      if (Array.isArray(artists)) {
        return artists.map((a: any) => ({
          id: a.id,
          name: a.name,
          posterUrl: a.posterUrl || `${cleanUrl}/Items/${a.id}/Images/Primary?maxWidth=600&api_key=${session.token}`,
          albumCount: a.albumsCount || 0,
          songCount: 0,
        }));
      }
    } catch (err) {
      console.warn('Tauri fetch_music_artists failed, using HTTP fallback:', err);
    }
  }
  let url = `${cleanUrl}/Artists/${endpoint}?userId=${session.userId}&SortBy=SortName&SortOrder=Ascending&Fields=ItemCounts,Overview,Genres`;
  if (cleanPid && cleanPid.length === 32) {
    url += `&parentId=${cleanPid}`;
  }
  const h = authHeader(session.token);
  try {
    const res = await fetch(url, {
      headers: { Authorization: h, 'X-Emby-Authorization': h },
    });
    if (!res.ok) return [];
    const data = await res.json();
    return (data.Items || []).map((a: any) => ({
      id: a.Id,
      name: a.Name,
      posterUrl: `${cleanUrl}/Items/${a.Id}/Images/Primary?maxWidth=600&api_key=${session.token}`,
      albumCount: a.AlbumCount || 0,
      songCount: a.SongCount || 0,
    }));
  } catch (err) {
    console.warn(`fetchMusicArtists (${endpoint}) error:`, err);
    return [];
  }
}

export async function fetchSeriesEpisodes(session: JellyfinSession, seriesId: string): Promise<MediaItem[]> {
  if (isTauri()) {
    try {
      const items: any[] = await invoke('fetch_series_episodes', {
        serverUrl: session.serverUrl,
        seriesId,
        userId: session.userId,
        token: session.token,
      });
      if (Array.isArray(items)) {
        return items.map((item) => mapJellyfinItemToMedia(item, session));
      }
    } catch (e) {
      console.warn('Tauri fetch_series_episodes failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Shows/${seriesId}/Episodes?userId=${session.userId}&Fields=Overview,Genres,MediaStreams,MediaSources,ProductionLocations,OriginalTitle,CommunityRating,OfficialRating`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      'Authorization': h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];
  const data = await res.json();
  return (data.Items || []).map((item: any) => mapJellyfinItemToMedia(item, session));
}

export interface PlaybackOptions {
  sourceId?: string;
  audioIndex?: number;
  subtitleIndex?: number; // -1 for off/none
  audioLang?: string;
  subtitleLang?: string;
  startSeconds?: number;
}

const PREFS_STORAGE_KEY = 'crustyfin_media_preferences_v1';
const DEFAULT_MEDIA_PREFS: UserMediaPreferences = {
  preferredAudioLanguage: 'original',
  defaultSubtitleMode: 'off',
  preferredSubtitleLanguage: 'eng',
};

export function getUserMediaPreferences(): UserMediaPreferences {
  try {
    const saved = localStorage.getItem(PREFS_STORAGE_KEY);
    if (saved) return { ...DEFAULT_MEDIA_PREFS, ...JSON.parse(saved) };
  } catch {}
  return DEFAULT_MEDIA_PREFS;
}

export function saveUserMediaPreferences(prefs: UserMediaPreferences): void {
  try {
    localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {}
}

const MPV_SETTINGS_KEY = 'crustyfin_mpv_settings';

export const DEFAULT_MPV_SETTINGS: MpvEngineSettings = {
  hwdec: 'nvdec',
  cacheSize: '2048',
  passthrough: true,
};

export function getMpvEngineSettings(): MpvEngineSettings {
  try {
    const saved = localStorage.getItem(MPV_SETTINGS_KEY);
    if (saved) return { ...DEFAULT_MPV_SETTINGS, ...JSON.parse(saved) };
  } catch {}
  return DEFAULT_MPV_SETTINGS;
}

export function saveMpvEngineSettings(settings: MpvEngineSettings): void {
  try {
    localStorage.setItem(MPV_SETTINGS_KEY, JSON.stringify(settings));
  } catch {}
}

/**
 * Detects the native spoken language codes for a given media item
 * using ProductionLocations, Genres, and OriginalTitle script heuristics.
 */
export function detectNativeLanguageCodes(item: MediaItem): string[] {
  const locs = (item.productionLocations || []).map((l) => l.toLowerCase());
  const genres = (item.genres || []).map((g) => g.toLowerCase());
  const origTitle = item.originalTitle || '';
  const title = item.title || '';

  // 1. Anime genre check -> Japanese
  if (genres.some((g) => g.includes('anime'))) {
    return ['jpn', 'ja'];
  }

  // 2. Production Locations check
  for (const loc of locs) {
    if (loc.includes('japan')) return ['jpn', 'ja'];
    if (loc.includes('korea')) return ['kor', 'ko'];
    if (loc.includes('france')) return ['fra', 'fre', 'fr'];
    if (loc.includes('germany') || loc.includes('austria')) return ['deu', 'ger', 'de'];
    if (loc.includes('italy')) return ['ita', 'it'];
    if (
      loc.includes('spain') ||
      loc.includes('mexico') ||
      loc.includes('argentina') ||
      loc.includes('colombia') ||
      loc.includes('chile')
    ) {
      return ['spa', 'es'];
    }
    if (
      loc.includes('russia') ||
      loc.includes('soviet') ||
      loc.includes('ussr') ||
      loc.includes('belarus') ||
      loc.includes('ukraine')
    ) {
      return ['rus', 'ru'];
    }
    if (loc.includes('china') || loc.includes('hong kong') || loc.includes('taiwan')) {
      return ['zho', 'chi', 'zh'];
    }
    if (loc.includes('india')) {
      return ['hin', 'hi', 'tam', 'ta', 'tel', 'te', 'eng', 'en'];
    }
    if (loc.includes('sweden')) return ['swe', 'sv'];
    if (loc.includes('norway')) return ['nor', 'no'];
    if (loc.includes('denmark')) return ['dan', 'da'];
    if (loc.includes('poland')) return ['pol', 'pl'];
    if (
      loc.includes('united states') ||
      loc.includes('usa') ||
      loc.includes('united kingdom') ||
      loc.includes('britain') ||
      loc.includes('uk') ||
      loc.includes('canada') ||
      loc.includes('australia') ||
      loc.includes('new zealand') ||
      loc.includes('ireland')
    ) {
      return ['eng', 'en'];
    }
  }

  // 3. Script analysis on OriginalTitle
  if (/[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff]/.test(origTitle)) {
    return ['jpn', 'ja'];
  }
  if (/[\uac00-\ud7af]/.test(origTitle)) {
    return ['kor', 'ko'];
  }
  if (/[\u0400-\u04ff]/.test(origTitle) && /[\u0400-\u04ff]/.test(title)) {
    // Both original title and current title have Cyrillic -> genuinely native Russian
    return ['rus', 'ru'];
  }

  // 4. Default for Western/Hollywood catalog
  return ['eng', 'en'];
}

/**
 * Scores and ranks audio tracks to find the optimal native audio track,
 * specifically handling Russian tracker remuxes where a Russian dub is tagged as default.
 */
export function scoreAndRankAudioTracks(
  streams: MediaStreamTrack[],
  targetLanguageCodes: string[],
  penalizeDubTags: boolean
): MediaStreamTrack[] {
  const scored = streams.map((track) => {
    let score = 0;
    const title = ((track.displayTitle || '') + ' ' + (track.title || '')).toLowerCase();
    const lang = (track.language || '').toLowerCase().trim();

    // 1. Commentary or Audio Description: heavy penalty (-5000)
    const isCommentary =
      /commentary|комментар|director|режиссер|podcast|описан|description|visually impaired|narrat/i.test(
        title
      );
    if (isCommentary) {
      score -= 5000;
    }

    // 2. Explicit Original markers: high bonus (+2000)
    const isOriginal = /\b(original|orig|оригинал|native|чистый)\b/i.test(title);
    if (isOriginal) {
      score += 2000;
    }

    // 3. Foreign dub tags penalty (RuTracker dubs: DUB, MVO, DVO, AVO, дубляж, etc.)
    if (penalizeDubTags) {
      const isDub =
        /\b(dub|дубляж|дублирован|mvo|dvo|avo|мво|дво|аво|закадр|многоголос|двуголос|полное дублирование|синхрон|лицензия|line)\b/i.test(
          title
        );
      if (isDub) {
        score -= 1200;
      }
    }

    // 4. Language matching
    const isTargetLang = targetLanguageCodes.includes(lang);
    if (isTargetLang) {
      score += 1000;
    } else if (lang === 'und' || !lang) {
      // Undefined language: check if title hints English/native
      if (targetLanguageCodes.includes('eng') && /eng|english/i.test(title)) {
        score += 800;
      } else {
        score += 100;
      }
    } else if (
      ['rus', 'ru'].includes(lang) &&
      !targetLanguageCodes.includes('rus') &&
      !targetLanguageCodes.includes('ru')
    ) {
      // Russian dub track on non-Russian movie (RuTracker remux case): heavy penalty
      score -= 800;
    } else {
      score -= 200;
    }

    // 5. Channels count (prefer surround sound / Atmos / 5.1 / 7.1)
    if (track.channels && track.channels >= 8) score += 60; // 7.1
    else if (track.channels && track.channels >= 6) score += 45; // 5.1
    else if (track.channels && track.channels >= 2) score += 15; // Stereo

    // 6. Lossless / High fidelity audio codecs
    const codecStr = ((track.codec || '') + ' ' + title).toLowerCase();
    if (/truehd|atmos|dts-hd|dts:x|flac|lpcm|pcm/.test(codecStr)) {
      score += 50;
    } else if (/dts|eac3|ddp|dolby digital plus/.test(codecStr)) {
      score += 25;
    } else if (/ac3|aac/.test(codecStr)) {
      score += 10;
    }

    // 7. Bitrate tiebreaker
    if (track.bitRate) {
      score += Math.min(20, Math.round(track.bitRate / 100000));
    }

    // 8. isDefault flag: slight bonus, but won't overcome foreign dub penalty
    if (track.isDefault) {
      score += 10;
    }

    return { track, score };
  });

  scored.sort((a, b) => b.score - a.score);
  return scored.map((s) => s.track);
}

/**
 * Selects the optimal audio track for playback or preselection in UI.
 */
export function selectPreferredAudioTrack(
  item: MediaItem,
  audioStreams: MediaStreamTrack[],
  preferredLang?: string
): MediaStreamTrack | undefined {
  if (!audioStreams || audioStreams.length === 0) return undefined;
  if (audioStreams.length === 1) return audioStreams[0];

  const targetLang = (preferredLang || 'original').toLowerCase().trim();

  // If user selected a specific language preference (e.g. 'eng', 'jpn', 'fre', etc.)
  if (targetLang !== 'original' && targetLang !== 'any') {
    const langCodes =
      targetLang === 'eng'
        ? ['eng', 'en']
        : targetLang === 'jpn'
        ? ['jpn', 'ja']
        : targetLang === 'fre'
        ? ['fra', 'fre', 'fr']
        : targetLang === 'spa'
        ? ['spa', 'es']
        : targetLang === 'ger'
        ? ['deu', 'ger', 'de']
        : [targetLang];

    const matching = audioStreams.filter((s) => {
      const l = (s.language || '').toLowerCase().trim();
      return langCodes.includes(l);
    });

    if (matching.length > 0) {
      return scoreAndRankAudioTracks(matching, langCodes, false)[0];
    }
  }

  // If user selected 'any'
  if (targetLang === 'any') {
    const def = audioStreams.find((s) => s.isDefault);
    return def || audioStreams[0];
  }

  // 'original' / Native language detection mode (default and recommended)
  const nativeCodes = detectNativeLanguageCodes(item);
  const ranked = scoreAndRankAudioTracks(audioStreams, nativeCodes, true);
  return ranked[0] || audioStreams[0];
}

/**
 * Returns a valid comma-separated ISO language list for MPV --alang
 */
export function getMpvAudioLangArg(item: MediaItem, preferredLang?: string): string {
  const pref = (preferredLang || 'original').toLowerCase().trim();
  if (pref !== 'original' && pref !== 'any') {
    return pref === 'eng'
      ? 'eng,en'
      : pref === 'jpn'
      ? 'jpn,ja'
      : pref === 'fre'
      ? 'fra,fre,fr'
      : pref === 'spa'
      ? 'spa,es'
      : pref === 'ger'
      ? 'deu,ger,de'
      : pref;
  }
  const native = detectNativeLanguageCodes(item);
  const combined = Array.from(new Set([...native, 'eng', 'en']));
  return combined.join(',');
}

export async function launchNativeMpv(
  session: JellyfinSession,
  playableItem: MediaItem,
  options?: PlaybackOptions,
  customHwdec?: string
): Promise<string> {
  const prefs = getUserMediaPreferences();
  const mpvSettings = getMpvEngineSettings();
  const hwdec = customHwdec || mpvSettings.hwdec || 'auto-safe';
  const isAudio = playableItem.mediaType === 'Audio';
  const endpoint = isAudio ? 'Audio' : 'Videos';
  
  // In Tauri native player, pass token via HTTP headers to avoid leaking in CLI args / process table
  let streamUrl = isTauri()
    ? `${session.serverUrl}/${endpoint}/${playableItem.id}/stream?static=true`
    : `${session.serverUrl}/${endpoint}/${playableItem.id}/stream?static=true&api_key=${session.token}`;
  if (options?.sourceId) {
    streamUrl += `&MediaSourceId=${options.sourceId}`;
  }

  const title = playableItem.seriesTitle
    ? `${playableItem.seriesTitle} - ${playableItem.title}`
    : playableItem.albumArtist
    ? `${playableItem.albumArtist} - ${playableItem.title}`
    : playableItem.title;

  const startSeconds = options?.startSeconds ?? (playableItem.playbackPositionSeconds || 0);

  // Audio track identification
  let audioId: string | undefined =
    options?.audioIndex !== undefined ? String(options.audioIndex) : undefined;

  // Resolve audio streams from selected media source or top-level streams
  const activeSource = options?.sourceId
    ? playableItem.mediaSources?.find((s) => s.id === options.sourceId)
    : playableItem.mediaSources?.[0];
  const candidateStreams = activeSource?.mediaStreams?.length
    ? activeSource.mediaStreams
    : (playableItem.mediaStreams || []);
  const audioStreams = candidateStreams.filter((s) => s.type === 'Audio');

  // If no explicit audio track was chosen, auto-detect the native language track
  if (!audioId && audioStreams.length > 0) {
    const best = selectPreferredAudioTrack(playableItem, audioStreams, prefs.preferredAudioLanguage);
    if (best) {
      audioId = String(best.index);
    }
  }

  // Subtitle track identification
  let subtitleId: string | undefined;
  if (options?.subtitleIndex !== undefined) {
    subtitleId = options.subtitleIndex === -1 ? 'no' : String(options.subtitleIndex);
  } else if (prefs.defaultSubtitleMode === 'off') {
    subtitleId = 'no';
  }

  // Audio language preference: pass valid ISO codes (e.g. 'eng,en'), never 'original'
  let audioLang: string | undefined;
  if (prefs.preferredAudioLanguage && prefs.preferredAudioLanguage !== 'any') {
    audioLang = getMpvAudioLangArg(playableItem, prefs.preferredAudioLanguage);
  }

  // Subtitle language preference
  let subtitleLang: string | undefined;
  if (subtitleId !== 'no' && !subtitleId && prefs.preferredSubtitleLanguage) {
    subtitleLang = prefs.preferredSubtitleLanguage;
  }

  // Notify Jellyfin server that playback started
  reportPlaybackStart(session, playableItem.id);

  if (isTauri()) {
    return await invoke('launch_mpv_player', {
      streamUrl,
      title,
      startSeconds,
      hwdec,
      token: session.token,
      audioId: audioId || null,
      subtitleId: subtitleId || null,
      audioLang: audioLang || null,
      subtitleLang: subtitleLang || null,
      cacheSize: mpvSettings.cacheSize || '512',
      passthrough: !!mpvSettings.passthrough,
    });
  }

  window.open(streamUrl, '_blank');
  return 'Launched in browser';
}

export async function fetchItemDetails(
  session: JellyfinSession,
  itemId: string
): Promise<MediaItem> {
  if (isTauri()) {
    try {
      const item: any = await invoke('fetch_item_details', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        itemId,
        token: session.token,
      });
      if (item && item.id) {
        return mapJellyfinItemToMedia(item, session);
      }
    } catch (e) {
      console.warn('Tauri fetch_item_details failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Users/${session.userId}/Items/${itemId}?Fields=Overview,Genres,MediaStreams,MediaSources,People,Taglines,Chapters,UserData,OfficialRating,CommunityRating,OriginalTitle,ParentIndexNumber,IndexNumber,RunTimeTicks,ProductionLocations`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) {
    throw new Error(`Failed to fetch item details: HTTP ${res.status}`);
  }

  const data = await res.json();
  return mapJellyfinItemToMedia(data, session);
}

export async function fetchShowSeasons(
  session: JellyfinSession,
  seriesId: string
): Promise<SeasonItem[]> {
  if (isTauri()) {
    try {
      const seasons: SeasonItem[] = await invoke('fetch_show_seasons', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        seriesId,
        token: session.token,
      });
      if (Array.isArray(seasons)) {
        return seasons;
      }
    } catch (e) {
      console.warn('Tauri fetch_show_seasons failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Shows/${seriesId}/Seasons?userId=${session.userId}&Fields=Overview,PrimaryImageAspectRatio,UserData,ChildCount,ImageTags,BackdropImageTags`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((s: any) => {
    const primaryTag = s.ImageTags?.Primary;
    const posterUrl = primaryTag
      ? `${session.serverUrl}/Items/${s.Id}/Images/Primary?maxWidth=600&tag=${primaryTag}&api_key=${session.token}`
      : `${session.serverUrl}/Items/${s.Id}/Images/Primary?maxWidth=600&api_key=${session.token}`;

    const backdropTag = s.ImageTags?.Backdrop || s.BackdropImageTags?.[0];
    const backdropUrl = backdropTag
      ? `${session.serverUrl}/Items/${s.Id}/Images/Backdrop/0?maxWidth=1920&tag=${backdropTag}&api_key=${session.token}`
      : `${session.serverUrl}/Items/${seriesId}/Images/Backdrop/0?maxWidth=1920&api_key=${session.token}`;

    return {
      id: s.Id,
      name: s.Name || `Season ${s.IndexNumber ?? 1}`,
      seriesId,
      seriesName: s.SeriesName,
      seasonNumber: s.IndexNumber ?? 1,
      overview: s.Overview || '',
      posterUrl,
      backdropUrl,
      isPlayed: s.UserData?.Played ?? false,
      episodeCount: s.ChildCount || 0,
      primaryImageTag: primaryTag,
    };
  });
}

export async function fetchSeasonEpisodes(
  session: JellyfinSession,
  seriesId: string,
  seasonId: string
): Promise<MediaItem[]> {
  if (isTauri()) {
    try {
      const episodes: any[] = await invoke('fetch_season_episodes', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        seriesId,
        seasonId,
        token: session.token,
      });
      if (Array.isArray(episodes)) {
        return episodes.map((e) => mapJellyfinItemToMedia(e, session));
      }
    } catch (e) {
      console.warn('Tauri fetch_season_episodes failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Shows/${seriesId}/Episodes?seasonId=${seasonId}&userId=${session.userId}&Fields=Overview,Genres,MediaStreams,MediaSources,UserData,PrimaryImageAspectRatio,IndexNumber,ParentIndexNumber,RunTimeTicks`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];

  const data = await res.json();
  return (data.Items || []).map((e: any) => mapJellyfinItemToMedia(e, session));
}

export async function setItemWatchedStatus(
  session: JellyfinSession,
  itemId: string,
  played: boolean
): Promise<boolean> {
  if (isTauri()) {
    try {
      const cmd = played ? 'mark_item_played' : 'mark_item_unplayed';
      await invoke(cmd, {
        serverUrl: session.serverUrl,
        userId: session.userId,
        itemId,
        token: session.token,
      });
      return true;
    } catch (err) {
      console.warn('Tauri mark item played/unplayed failed, using HTTP fallback:', err);
    }
  }

  const url = `${session.serverUrl}/Users/${session.userId}/PlayedItems/${itemId}`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    method: played ? 'POST' : 'DELETE',
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  return res.ok;
}

export async function setItemFavoriteStatus(
  session: JellyfinSession,
  itemId: string,
  isFavorite: boolean
): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('set_item_favorite', {
        serverUrl: session.serverUrl,
        userId: session.userId,
        itemId,
        isFavorite,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri set_item_favorite failed, using fallback:', e);
    }
  }

  const method = isFavorite ? 'POST' : 'DELETE';
  const url = `${session.serverUrl}/Users/${session.userId}/FavoriteItems/${itemId}`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      method,
      headers: {
        Authorization: h,
        'X-Emby-Authorization': h,
      },
    });
    return res.ok;
  } catch (err) {
    console.warn('Could not update favorite status:', err);
    return false;
  }
}

/**
 * Fetches all current images configured for a media item
 */
export async function fetchItemImages(
  session: JellyfinSession,
  itemId: string
): Promise<ItemImageInfo[]> {
  if (isTauri()) {
    try {
      const images: any[] = await invoke('fetch_item_images', {
        serverUrl: session.serverUrl,
        itemId,
        token: session.token,
      });
      if (Array.isArray(images)) return images;
    } catch (e) {
      console.warn('Tauri fetch_item_images failed, using fallback:', e);
    }
  }

  const url = `${session.serverUrl}/Items/${itemId}/Images`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) return [];
  const data = await res.json();
  return Array.isArray(data) ? data : [];
}

/**
 * Searches and scrapes high quality remote images from providers (TheMovieDb, FanArt, etc.)
 */
export async function fetchRemoteImages(
  session: JellyfinSession,
  itemId: string,
  type?: string,
  includeAllLanguages = true
): Promise<RemoteImagesResult> {
  if (isTauri()) {
    try {
      const data: any = await invoke('fetch_remote_images', {
        serverUrl: session.serverUrl,
        itemId,
        imageType: type || null,
        token: session.token,
      });
      if (data) {
        return {
          Images: data.Images || [],
          TotalRecordCount: data.TotalRecordCount || data.Images?.length || 0,
          Providers: data.Providers || [],
        };
      }
    } catch (e) {
      console.warn('Tauri fetch_remote_images failed, using fallback:', e);
    }
  }

  let url = `${session.serverUrl}/Items/${itemId}/RemoteImages?IncludeAllLanguages=${includeAllLanguages}`;
  if (type && type !== 'All') {
    url += `&Type=${encodeURIComponent(type)}`;
  }
  const h = authHeader(session.token);
  const res = await fetch(url, {
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  if (!res.ok) {
    return { Images: [], TotalRecordCount: 0, Providers: [] };
  }

  const data = await res.json();
  return {
    Images: data.Images || [],
    TotalRecordCount: data.TotalRecordCount || data.Images?.length || 0,
    Providers: data.Providers || [],
  };
}

/**
 * Downloads a scraped remote image and applies it to the media item
 */
export async function downloadRemoteImage(
  session: JellyfinSession,
  itemId: string,
  type: string,
  imageUrl: string,
  providerName?: string
): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('download_remote_image', {
        serverUrl: session.serverUrl,
        itemId,
        imageType: type,
        imageUrl,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri download_remote_image failed, using fallback:', e);
    }
  }

  let url = `${session.serverUrl}/Items/${itemId}/RemoteImages/Download?Type=${encodeURIComponent(type)}&ImageUrl=${encodeURIComponent(imageUrl)}`;
  if (providerName) {
    url += `&ProviderName=${encodeURIComponent(providerName)}`;
  }
  const h = authHeader(session.token);
  const res = await fetch(url, {
    method: 'POST',
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  return res.ok;
}

/**
 * Deletes an image from a media item
 */
export async function deleteItemImage(
  session: JellyfinSession,
  itemId: string,
  imageType: string,
  imageIndex?: number
): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('delete_item_image', {
        serverUrl: session.serverUrl,
        itemId,
        imageType,
        index: imageIndex !== undefined ? imageIndex : null,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri delete_item_image failed, using fallback:', e);
    }
  }

  const path = imageIndex !== undefined ? `${imageType}/${imageIndex}` : imageType;
  const url = `${session.serverUrl}/Items/${itemId}/Images/${path}`;
  const h = authHeader(session.token);
  const res = await fetch(url, {
    method: 'DELETE',
    headers: {
      Authorization: h,
      'X-Emby-Authorization': h,
    },
  });

  return res.ok;
}

export async function reportPlaybackStart(
  session: JellyfinSession,
  itemId: string
): Promise<void> {
  if (isTauri()) {
    try {
      await invoke('report_playback_start', {
        serverUrl: session.serverUrl,
        itemId,
        token: session.token,
      });
      return;
    } catch (e) {
      console.warn('Tauri report_playback_start failed, using fallback:', e);
    }
  }

  try {
    const url = `${session.serverUrl}/Sessions/Playing`;
    const h = authHeader(session.token);
    await fetch(url, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: h,
        'X-Emby-Authorization': h,
      },
      body: JSON.stringify({
        ItemId: itemId,
        PlayMethod: 'DirectPlay',
      }),
    });
  } catch {}
}

export async function reportPlaybackStopped(
  session: JellyfinSession,
  itemId: string,
  positionSeconds: number
): Promise<void> {
  if (isTauri()) {
    try {
      await invoke('report_playback_stopped', {
        serverUrl: session.serverUrl,
        itemId,
        positionTicks: Math.round(positionSeconds * 10000000),
        token: session.token,
      });
      return;
    } catch (e) {
      console.warn('Tauri report_playback_stopped failed, using fallback:', e);
    }
  }

  try {
    const url = `${session.serverUrl}/Sessions/Playing/Stopped`;
    const h = authHeader(session.token);
    await fetch(url, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Authorization: h,
        'X-Emby-Authorization': h,
      },
      body: JSON.stringify({
        ItemId: itemId,
        PositionTicks: Math.round(positionSeconds * 10000000),
      }),
    });
  } catch {}
}

export async function resolvePlayableItem(
  session: JellyfinSession,
  media: MediaItem
): Promise<MediaItem> {
  if (media.mediaType === 'Series') {
    try {
      const episodes = await fetchSeriesEpisodes(session, media.id);
      if (episodes.length > 0) {
        const next = episodes.find((e) => !e.isPlayed) || episodes[0];
        return {
          ...next,
          seriesTitle: media.title,
          backdropUrl: next.backdropUrl || media.backdropUrl,
        };
      }
    } catch (e) {
      console.warn('Could not resolve series episode:', e);
    }
  } else if (media.mediaType === 'MusicAlbum') {
    try {
      const tracks = await fetchUserLibraryItems(session, media.id, undefined, 1);
      if (tracks.length > 0) {
        return {
          ...tracks[0],
          albumArtist: media.albumArtist,
          title: `${media.title} - ${tracks[0].title}`,
          backdropUrl: media.backdropUrl || tracks[0].backdropUrl,
          posterUrl: media.posterUrl || tracks[0].posterUrl,
          mediaType: 'Audio',
        };
      }
    } catch (e) {
      console.warn('Could not resolve album track:', e);
    }
  } else if (!media.mediaStreams || media.mediaStreams.length === 0) {
    try {
      const detailed = await fetchItemDetails(session, media.id);
      return detailed;
    } catch {
      return media;
    }
  }
  return media;
}

export function buildStreamUrl(session: JellyfinSession, itemId: string): string {
  return `${session.serverUrl}/Videos/${itemId}/stream?static=true&api_key=${session.token}`;
}

export function buildHlsStreamUrl(session: JellyfinSession, itemId: string): string {
  return `${session.serverUrl}/Videos/${itemId}/main.m3u8?api_key=${session.token}`;
}

function mapJellyfinItemToMedia(item: any, session: JellyfinSession): MediaItem {
  // If item was already normalized by our Rust backend, preserve it completely
  if (item && item.id && item.backdropUrl && item.posterUrl && typeof item.directPlaySupported === 'boolean') {
    return item as MediaItem;
  }

  const id = item.Id || item.id || '';
  const title = item.Name || item.name || item.Title || item.title || 'Untitled';
  const rawType = item.Type || item.item_type || item.ItemType || item.type || 'Movie';
  const seriesTitle = item.SeriesName || item.series_name || item.seriesTitle;
  const seriesId = item.SeriesId || item.series_id || item.seriesId;
  const seasonId = item.SeasonId || item.season_id || item.seasonId;
  const albumArtist = item.AlbumArtist || item.album_artist || '';
  const seasonNumber = item.ParentIndexNumber || item.parent_index_number || item.SeasonNumber || item.season_number;
  const episodeNumber = item.IndexNumber || item.episode_number || item.episodeNumber;
  const year = item.ProductionYear || item.year || item.Year || new Date().getFullYear();
  const runTimeTicks = item.RunTimeTicks || item.run_time_ticks || 0;
  const runTimeSecs = runTimeTicks ? Math.floor(runTimeTicks / 10000000) : 1800;

  const userData = item.UserData || item.user_data || {};
  const posTicks = userData.PlaybackPositionTicks || userData.playback_position_ticks;
  const posSecs = posTicks ? Math.floor(posTicks / 10000000) : undefined;
  const isPlayed = userData.Played ?? userData.played ?? false;
  const isFavorite = userData.IsFavorite ?? userData.is_favorite ?? false;

  const overview = item.Overview || item.overview || '';
  const genres = item.Genres || item.genres || [rawType];

  // Parse MediaSources (Multiple versions, e.g. 4K Remux vs 4K Compressed)
  const rawSources = item.MediaSources || item.media_sources || [];
  const mediaSources: MediaSourceItem[] = rawSources.map((s: any) => ({
    id: s.Id || s.id,
    name: s.Name || s.name || 'Default File',
    path: s.Path || s.path,
    container: s.Container || s.container,
    size: s.Size || s.size,
    bitrate: s.Bitrate || s.bitrate,
    videoType: s.VideoType || s.video_type,
    mediaStreams: (s.MediaStreams || s.media_streams || []).map((st: any) => ({
      index: st.Index ?? st.index ?? 0,
      type: st.Type || st.type || 'Video',
      codec: st.Codec || st.codec || '',
      language: st.Language || st.language || '',
      displayTitle: st.DisplayTitle || st.display_title || st.Title || st.title || '',
      title: st.Title || st.title,
      isDefault: st.IsDefault ?? st.is_default ?? false,
      isForced: st.IsForced ?? st.is_forced ?? false,
      channels: st.Channels || st.channels,
      channelLayout: st.ChannelLayout || st.channel_layout,
      bitRate: st.BitRate || st.bit_rate,
      width: st.Width || st.width,
      height: st.Height || st.height,
    })),
  }));

  // Parse top-level MediaStreams (or fall back to first MediaSource streams)
  const rawStreams = (Array.isArray(item.MediaStreams) && item.MediaStreams.length > 0)
    ? item.MediaStreams
    : (Array.isArray(item.media_streams) && item.media_streams.length > 0)
    ? item.media_streams
    : (Array.isArray(item.MediaSources?.[0]?.MediaStreams) && item.MediaSources[0].MediaStreams.length > 0)
    ? item.MediaSources[0].MediaStreams
    : [];

  const mediaStreams: MediaStreamTrack[] = Array.isArray(rawStreams)
    ? rawStreams.map((st: any) => ({
        index: st.Index ?? st.index ?? 0,
        type: st.Type || st.type || 'Video',
        codec: st.Codec || st.codec || '',
        language: st.Language || st.language || '',
        displayTitle: st.DisplayTitle || st.display_title || st.Title || st.title || '',
        title: st.Title || st.title,
        isDefault: st.IsDefault ?? st.is_default ?? false,
        isForced: st.IsForced ?? st.is_forced ?? false,
        channels: st.Channels || st.channels,
        channelLayout: st.ChannelLayout || st.channel_layout,
        bitRate: st.BitRate || st.bit_rate,
        width: st.Width || st.width,
        height: st.Height || st.height,
      }))
    : [];

  const videoStream = mediaStreams.find((s) => s.type === 'Video');
  const audioStream = mediaStreams.find((s) => s.type === 'Audio');

  const rawVideoStream = Array.isArray(rawStreams)
    ? rawStreams.find((s: any) => (s.Type || s.type)?.toLowerCase() === 'video')
    : undefined;

  let isHdr = false;
  if (rawVideoStream) {
    const vr = String(rawVideoStream.VideoRange || rawVideoStream.video_range || '').toUpperCase();
    const vrt = String(rawVideoStream.VideoRangeType || rawVideoStream.video_range_type || '').toUpperCase();
    const dt = String(rawVideoStream.DisplayTitle || rawVideoStream.display_title || '').toUpperCase();
    const cp = String(rawVideoStream.ColorPrimaries || rawVideoStream.color_primaries || '').toLowerCase();
    const ct = String(rawVideoStream.ColorTransfer || rawVideoStream.color_transfer || '').toLowerCase();
    isHdr = vr.includes('HDR') || vr.includes('DOVI') || vrt.includes('HDR') || vrt.includes('DOVI')
      || dt.includes('HDR') || dt.includes('DOVI') || dt.includes('DOLBY VISION') || dt.includes('DV')
      || cp.includes('bt2020') || ct.includes('2084') || ct.includes('b67')
      || Boolean(rawVideoStream.VideoDoViTitle) || Boolean(rawVideoStream.IsHDR);
  }

  const width = videoStream?.width;
  const height = videoStream?.height;
  const dt = String(videoStream?.displayTitle || '').toUpperCase();

  let resStr = '1080p';
  const is4k = (width && width >= 3200) || (height && height >= 1800) || dt.includes('4K') || dt.includes('2160P') || dt.includes('UHD');
  const is1440p = !is4k && ((width && width >= 2400) || (height && height >= 1350) || dt.includes('1440P') || dt.includes('2K'));
  const is1080p = !is4k && !is1440p && ((width && width >= 1600) || (height && height >= 900) || dt.includes('1080P') || dt.includes('FHD'));
  const is720p = !is4k && !is1440p && !is1080p && ((width && width >= 1100) || (height && height >= 650) || dt.includes('720P') || dt.includes('HD'));
  const is480p = !is4k && !is1440p && !is1080p && !is720p && ((width && width > 0) || (height && height > 0) || dt.includes('480P') || dt.includes('SD'));

  if (is4k) {
    resStr = isHdr ? '4K HDR' : '4K';
  } else if (is1440p) {
    resStr = isHdr ? '1440p HDR' : '1440p';
  } else if (is1080p) {
    resStr = isHdr ? '1080p HDR' : '1080p';
  } else if (is720p) {
    resStr = '720p';
  } else if (is480p) {
    resStr = '480p';
  } else if (!rawVideoStream && rawType === 'Series') {
    resStr = '';
  }

  const audioCodec =
    audioStream?.displayTitle || audioStream?.codec || 'Stereo';

  // Parse Cast & Crew
  const rawPeople = item.People || item.people || [];
  const people: CastMember[] = Array.isArray(rawPeople)
    ? rawPeople.slice(0, 24).map((p: any) => {
        const pName = (p.Name || p.name || '').trim();
        const pId = p.Id || p.id;
        // Jellyfin person image endpoint:
        // /Persons/{name}/Images/Primary reliably serves the actor's photo even when PrimaryImageTag is omitted in item metadata
        let imageUrl: string | undefined = undefined;
        if (p.PrimaryImageTag && pId) {
          imageUrl = `${session.serverUrl}/Items/${pId}/Images/Primary?maxWidth=300&tag=${p.PrimaryImageTag}&api_key=${session.token}`;
        } else if (pName) {
          imageUrl = `${session.serverUrl}/Persons/${encodeURIComponent(pName)}/Images/Primary?maxWidth=300&api_key=${session.token}`;
        } else if (pId) {
          imageUrl = `${session.serverUrl}/Items/${pId}/Images/Primary?maxWidth=300&api_key=${session.token}`;
        }

        return {
          id: pId || pName,
          name: pName,
          role: p.Role || p.role || p.Type || p.type,
          type: p.Type || p.type,
          imageUrl,
        };
      })
    : [];

  const posterUrl =
    item.posterUrl ||
    item.poster_url ||
    `${session.serverUrl}/Items/${id}/Images/Primary?maxWidth=600&api_key=${session.token}`;
  
  const backdropTags = item.BackdropImageTags || item.backdrop_image_tags;
  const parentBackdropTags = item.ParentBackdropImageTags || item.parent_backdrop_image_tags;
  const parentBackdropId =
    item.ParentBackdropItemId ||
    item.parent_backdrop_item_id ||
    item.SeriesId ||
    item.series_id ||
    seriesId;

  let backdropUrl =
    item.backdropUrl && item.backdropUrl !== posterUrl
      ? item.backdropUrl
      : item.backdrop_url && item.backdrop_url !== posterUrl
      ? item.backdrop_url
      : undefined;

  if (!backdropUrl) {
    if (Array.isArray(backdropTags) && backdropTags.length > 0) {
      backdropUrl = `${session.serverUrl}/Items/${id}/Images/Backdrop/0?maxWidth=1920&api_key=${session.token}`;
    } else if (parentBackdropId && Array.isArray(parentBackdropTags) && parentBackdropTags.length > 0) {
      backdropUrl = `${session.serverUrl}/Items/${parentBackdropId}/Images/Backdrop/0?maxWidth=1920&api_key=${session.token}`;
    } else if (parentBackdropId) {
      backdropUrl = `${session.serverUrl}/Items/${parentBackdropId}/Images/Backdrop/0?maxWidth=1920&api_key=${session.token}`;
    } else if (item.ImageTags?.Thumb) {
      backdropUrl = `${session.serverUrl}/Items/${id}/Images/Thumb?maxWidth=1920&api_key=${session.token}`;
    } else {
      backdropUrl = item.backdropUrl || item.backdrop_url || posterUrl;
    }
  }

  const logoTags = item.ImageTags?.Logo || item.image_tags?.Logo || item.image_tags?.logo;
  const parentLogoId = item.ParentLogoItemId || item.parent_logo_item_id || item.SeriesId || item.series_id || seriesId;
  const parentLogoTag = item.ParentLogoImageTag || item.parent_logo_image_tag;

  let logoUrl: string | undefined = item.logoUrl || item.logo_url || undefined;
  if (!logoUrl) {
    if (logoTags) {
      logoUrl = `${session.serverUrl}/Items/${id}/Images/Logo?maxWidth=800&api_key=${session.token}`;
    } else if (parentLogoId && parentLogoTag) {
      logoUrl = `${session.serverUrl}/Items/${parentLogoId}/Images/Logo?maxWidth=800&api_key=${session.token}`;
    } else if (id) {
      logoUrl = `${session.serverUrl}/Items/${id}/Images/Logo?maxWidth=800&api_key=${session.token}`;
    }
  }

  const streamUrl = buildStreamUrl(session, id);

  const thumbTag = item.ImageTags?.Thumb || item.image_tags?.Thumb || item.image_tags?.thumb;
  const parentThumbId =
    item.ParentThumbItemId ||
    item.parent_thumb_item_id ||
    item.SeriesId ||
    item.series_id ||
    seriesId;
  const parentThumbTag =
    item.ParentThumbImageTag ||
    item.parent_thumb_image_tag ||
    item.SeriesThumbImageTag ||
    item.series_thumb_image_tag;

  let thumbUrl: string | undefined = item.thumbUrl || item.thumb_url || undefined;
  if (!thumbUrl) {
    if (thumbTag) {
      thumbUrl = `${session.serverUrl}/Items/${id}/Images/Thumb?maxWidth=1920&tag=${thumbTag}&api_key=${session.token}`;
    } else if (parentThumbId && parentThumbTag) {
      thumbUrl = `${session.serverUrl}/Items/${parentThumbId}/Images/Thumb?maxWidth=1920&tag=${parentThumbTag}&api_key=${session.token}`;
    } else if (rawType === 'Episode' && (item.ImageTags?.Primary || item.PrimaryImageTag)) {
      // In Jellyfin, an episode's Primary image IS its 16:9 episode thumbnail frame!
      thumbUrl = `${session.serverUrl}/Items/${id}/Images/Primary?maxWidth=600&api_key=${session.token}`;
    } else if (thumbTag) {
      thumbUrl = `${session.serverUrl}/Items/${id}/Images/Thumb?maxWidth=1920&api_key=${session.token}`;
    } else if (parentThumbId) {
      thumbUrl = `${session.serverUrl}/Items/${parentThumbId}/Images/Thumb?maxWidth=1920&api_key=${session.token}`;
    } else if (rawType === 'Episode') {
      thumbUrl = posterUrl;
    }
  }

  return {
    id,
    title,
    seriesTitle,
    seriesId,
    seasonId,
    albumArtist,
    seasonNumber,
    episodeNumber,
    year: typeof year === 'number' ? year : parseInt(year, 10) || new Date().getFullYear(),
    rating: item.OfficialRating || item.official_rating || 'PG',
    resolution: resStr,
    audioCodec: String(audioCodec).slice(0, 24),
    durationMinutes: Math.round(runTimeSecs / 60),
    playbackPositionSeconds: posSecs,
    totalDurationSeconds: runTimeSecs,
    overview: overview || (rawType === 'Series' ? 'TV Series' : rawType === 'MusicAlbum' ? (albumArtist ? `Album by ${albumArtist}` : 'Music Album') : 'Feature Film'),
    tagline: Array.isArray(item.Taglines) && item.Taglines.length > 0 ? item.Taglines[0] : undefined,
    originalTitle: item.OriginalTitle || item.original_title,
    communityRating: typeof item.CommunityRating === 'number'
      ? item.CommunityRating
      : typeof item.community_rating === 'number'
      ? item.community_rating
      : undefined,
    officialRating: item.OfficialRating || item.official_rating || undefined,
    genres: Array.isArray(genres) && genres.length > 0 ? genres : [rawType],
    productionLocations: Array.isArray(item.ProductionLocations)
      ? item.ProductionLocations
      : Array.isArray(item.production_locations)
      ? item.production_locations
      : undefined,
    backdropUrl,
    posterUrl,
    thumbUrl,
    logoUrl,
    parentThumbItemId: parentThumbId,
    parentThumbImageTag: parentThumbTag,
    isPlayed,
    isFavorite,
    directPlaySupported: true,
    mediaType: rawType,
    streamUrl,
    mediaSources: mediaSources.length > 0 ? mediaSources : undefined,
    mediaStreams: mediaStreams.length > 0 ? mediaStreams : undefined,
    people: people.length > 0 ? people : undefined,
    dateCreated: item.DateCreated || item.date_created || undefined,
  };
}

// ==========================================
// JELLYFIN DASHBOARD & SERVER API METHODS
// ==========================================

export async function fetchServerSessions(session: JellyfinSession): Promise<ServerSessionInfo[]> {
  if (isTauri()) {
    try {
      const sessions: any[] = await invoke('fetch_server_sessions', {
        serverUrl: session.serverUrl,
        token: session.token,
      });
      if (Array.isArray(sessions)) return sessions;
    } catch (e) {
      console.warn('Tauri fetch_server_sessions failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/Sessions`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });

    if (!res.ok) return [];
    const data = await res.json();
    if (!Array.isArray(data)) return [];

    return data.map((s: any) => ({
      id: s.Id,
      userId: s.UserId,
      userName: s.UserName,
      client: s.Client,
      deviceName: s.DeviceName,
      deviceType: s.DeviceType,
      applicationVersion: s.ApplicationVersion,
      remoteEndPoint: s.RemoteEndPoint,
      isActive: Boolean(s.IsActive),
      nowPlayingItem: s.NowPlayingItem
        ? {
            id: s.NowPlayingItem.Id,
            name: s.NowPlayingItem.Name,
            type: s.NowPlayingItem.Type,
            seriesName: s.NowPlayingItem.SeriesName,
            episodeTitle: s.NowPlayingItem.EpisodeTitle,
            runTimeTicks: s.NowPlayingItem.RunTimeTicks,
            primaryImageTag: s.NowPlayingItem.PrimaryImageTag,
          }
        : undefined,
      playState: s.PlayState
        ? {
            positionTicks: s.PlayState.PositionTicks,
            isPaused: s.PlayState.IsPaused,
            playMethod: s.PlayState.PlayMethod,
            repeatMode: s.PlayState.RepeatMode,
          }
        : undefined,
      transcodingInfo: s.TranscodingInfo
        ? {
            audioCodec: s.TranscodingInfo.AudioCodec,
            videoCodec: s.TranscodingInfo.VideoCodec,
            container: s.TranscodingInfo.Container,
            isVideoDirect: s.TranscodingInfo.IsVideoDirect,
            isAudioDirect: s.TranscodingInfo.IsAudioDirect,
            bitrate: s.TranscodingInfo.Bitrate,
            transcodeReasons: s.TranscodingInfo.TranscodeReasons,
          }
        : undefined,
    }));
  } catch (e) {
    console.warn('Failed to fetch server sessions:', e);
    return [];
  }
}

export async function fetchScheduledTasks(session: JellyfinSession): Promise<ScheduledTaskInfo[]> {
  if (isTauri()) {
    try {
      const tasks: any[] = await invoke('fetch_scheduled_tasks', {
        serverUrl: session.serverUrl,
        token: session.token,
      });
      if (Array.isArray(tasks)) return tasks;
    } catch (e) {
      console.warn('Tauri fetch_scheduled_tasks failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/ScheduledTasks`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });

    if (!res.ok) return [];
    const data = await res.json();
    if (!Array.isArray(data)) return [];

    return data.map((t: any) => ({
      id: t.Id,
      name: t.Name,
      state: t.State,
      currentProgressPercentage: t.CurrentProgressPercentage,
      category: t.Category,
      description: t.Description,
      lastExecutionResult: t.LastExecutionResult
        ? {
            startTimeUtc: t.LastExecutionResult.StartTimeUtc,
            endTimeUtc: t.LastExecutionResult.EndTimeUtc,
            status: t.LastExecutionResult.Status,
            name: t.LastExecutionResult.Name,
          }
        : undefined,
    }));
  } catch (e) {
    console.warn('Failed to fetch scheduled tasks:', e);
    return [];
  }
}

export async function startScheduledTask(session: JellyfinSession, taskId: string): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('start_scheduled_task', {
        serverUrl: session.serverUrl,
        taskId,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri start_scheduled_task failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/ScheduledTasks/Running/${taskId}`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      method: 'POST',
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });
    return res.ok;
  } catch (e) {
    console.error('Failed to start scheduled task:', e);
    return false;
  }
}

export async function stopScheduledTask(session: JellyfinSession, taskId: string): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('stop_scheduled_task', {
        serverUrl: session.serverUrl,
        taskId,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri stop_scheduled_task failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/ScheduledTasks/Running/${taskId}`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      method: 'DELETE',
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });
    return res.ok;
  } catch (e) {
    console.error('Failed to stop scheduled task:', e);
    return false;
  }
}

export async function fetchActivityLogs(session: JellyfinSession, limit = 30): Promise<ActivityLogEntry[]> {
  if (isTauri()) {
    try {
      const logs: any[] = await invoke('fetch_activity_logs', {
        serverUrl: session.serverUrl,
        limit,
        token: session.token,
      });
      if (Array.isArray(logs)) return logs;
    } catch (e) {
      console.warn('Tauri fetch_activity_logs failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/System/ActivityLog/Entries?limit=${limit}`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });

    if (!res.ok) return [];
    const data = await res.json();
    return (data.Items || []).map((l: any) => ({
      id: l.Id,
      name: l.Name,
      overview: l.Overview,
      shortOverview: l.ShortOverview,
      type: l.Type,
      date: l.Date,
      severity: l.Severity,
    }));
  } catch (e) {
    console.warn('Failed to fetch activity logs:', e);
    return [];
  }
}

export async function fetchServerSystemInfo(session: JellyfinSession): Promise<ServerSystemInfo | null> {
  if (isTauri()) {
    try {
      const info: any = await invoke('fetch_server_system_info', {
        serverUrl: session.serverUrl,
        token: session.token,
      });
      if (info) return info;
    } catch (e) {
      console.warn('Tauri fetch_server_system_info failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/System/Info`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });

    if (!res.ok) return null;
    const data = await res.json();
    return {
      serverName: data.ServerName,
      version: data.Version,
      operatingSystem: data.OperatingSystem,
      architecture: data.SystemArchitecture,
      webSocketPortNumber: data.WebSocketPortNumber,
      hasPendingRestart: Boolean(data.HasPendingRestart),
    };
  } catch (e) {
    console.warn('Failed to fetch server system info:', e);
    return null;
  }
}

export async function fetchServerVirtualFolders(session: JellyfinSession): Promise<ServerVirtualFolder[]> {
  if (isTauri()) {
    try {
      const folders: any[] = await invoke('fetch_server_virtual_folders', {
        serverUrl: session.serverUrl,
        token: session.token,
      });
      if (Array.isArray(folders)) return folders;
    } catch (e) {
      console.warn('Tauri fetch_server_virtual_folders failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/Library/VirtualFolders`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });

    if (!res.ok) return [];
    const data = await res.json();
    if (!Array.isArray(data)) return [];

    return data.map((f: any) => ({
      name: f.Name,
      collectionType: f.CollectionType,
      itemId: f.ItemId,
      locations: Array.isArray(f.Locations) ? f.Locations : [],
    }));
  } catch (e) {
    console.warn('Failed to fetch virtual folders:', e);
    return [];
  }
}

export async function refreshItemMetadata(session: JellyfinSession, itemId: string): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('refresh_item_metadata', {
        serverUrl: session.serverUrl,
        itemId,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri refresh_item_metadata failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/Items/${itemId}/Refresh?MetadataRefreshMode=FullRefresh&ImageRefreshMode=FullRefresh&ReplaceAllMetadata=false&ReplaceAllImages=false`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      method: 'POST',
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });
    return res.ok;
  } catch (e) {
    console.error('Failed to refresh item metadata:', e);
    return false;
  }
}

export async function refreshLibraryScan(session: JellyfinSession): Promise<boolean> {
  if (isTauri()) {
    try {
      await invoke('refresh_library_scan', {
        serverUrl: session.serverUrl,
        token: session.token,
      });
      return true;
    } catch (e) {
      console.warn('Tauri refresh_library_scan failed, using fallback:', e);
    }
  }

  const cleanUrl = session.serverUrl.replace(/\/+$/, '');
  const url = `${cleanUrl}/Library/Refresh`;
  const h = authHeader(session.token);

  try {
    const res = await fetch(url, {
      method: 'POST',
      headers: {
        'Authorization': h,
        'X-Emby-Authorization': h,
        'X-Emby-Token': session.token,
      },
    });
    return res.ok;
  } catch (e) {
    console.error('Failed to trigger library refresh:', e);
    return false;
  }
}

