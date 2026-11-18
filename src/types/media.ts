export interface LibraryView {
  id: string;
  name: string;
  collectionType?: string; // 'movies', 'tvshows', 'music', 'playlists', etc.
}

export interface MediaStreamTrack {
  index: number;
  type: 'Video' | 'Audio' | 'Subtitle' | string;
  codec: string;
  language?: string;
  displayTitle?: string;
  title?: string;
  isDefault?: boolean;
  isForced?: boolean;
  channels?: number;
  channelLayout?: string;
  bitRate?: number;
  width?: number;
  height?: number;
}

export interface MediaSourceItem {
  id: string;
  name: string;
  path?: string;
  container?: string;
  size?: number;
  bitrate?: number;
  videoType?: string;
  mediaStreams: MediaStreamTrack[];
}

export interface CastMember {
  id: string;
  name: string;
  role?: string;
  type?: string;
  primaryImageTag?: string;
  imageUrl?: string;
}

export interface SeasonItem {
  id: string;
  name: string;
  seriesId: string;
  seriesName?: string;
  seasonNumber: number;
  overview?: string;
  posterUrl?: string;
  backdropUrl?: string;
  isPlayed?: boolean;
  episodeCount?: number;
  primaryImageTag?: string;
}

export interface MediaItem {
  id: string;
  title: string;
  seriesTitle?: string;
  seriesId?: string;
  seasonId?: string;
  seasonNumber?: number;
  episodeNumber?: number;
  albumArtist?: string;
  year: number;
  rating: string;
  resolution: '4K HDR' | '4K' | '1440p HDR' | '1440p' | '1080p HDR' | '1080p' | '720p' | '480p' | string;
  audioCodec: string;
  durationMinutes: number;
  playbackPositionSeconds?: number;
  totalDurationSeconds?: number;
  overview: string;
  tagline?: string;
  originalTitle?: string;
  genres: string[];
  backdropUrl: string;
  posterUrl: string;
  thumbUrl?: string;
  logoUrl?: string;
  parentThumbItemId?: string;
  parentThumbImageTag?: string;
  isPlayed?: boolean;
  isFavorite?: boolean;
  directPlaySupported: boolean;
  mediaType?: 'Movie' | 'Series' | 'Episode' | 'Audio' | 'MusicAlbum' | string;
  streamUrl?: string;
  mediaSources?: MediaSourceItem[];
  mediaStreams?: MediaStreamTrack[];
  people?: CastMember[];
  communityRating?: number;
  officialRating?: string;
  productionLocations?: string[];
  dateCreated?: string;
}

export interface UserMediaPreferences {
  preferredAudioLanguage: string; // 'original' | 'eng' | 'jpn' | 'fre' | 'spa' | 'ger' | 'any'
  defaultSubtitleMode: 'off' | 'forced' | 'always';
  preferredSubtitleLanguage: string; // 'eng' | 'fre' | 'spa' | 'jpn' | 'native'
}

export interface MpvEngineSettings {
  hwdec: string; // 'd3d11va' | 'nvdec' | 'vulkan'
  cacheSize: string; // '512' | '1024' | '2048'
  passthrough: boolean;
}

export type ActiveCategoryFilter = 'all' | 'favorites' | string;

export interface ItemImageInfo {
  ImageType: string; // 'Primary' | 'Backdrop' | 'Logo' | 'Thumb' | 'Banner' | 'Art' | 'Disc' | 'Box' | 'Clearart'
  ImageIndex?: number;
  ImageTag?: string;
  Path?: string;
  Width?: number;
  Height?: number;
  Size?: number;
}

export interface RemoteImageInfo {
  ProviderName?: string;
  Url: string;
  ThumbnailUrl?: string;
  Height?: number;
  Width?: number;
  CommunityRating?: number;
  VoteCount?: number;
  Language?: string;
  Type: string;
  RatingType?: string;
}

export interface RemoteImagesResult {
  Images: RemoteImageInfo[];
  TotalRecordCount: number;
  Providers: string[];
}

export interface ServerSessionInfo {
  id: string;
  userId?: string;
  userName?: string;
  client?: string;
  deviceName?: string;
  deviceType?: string;
  applicationVersion?: string;
  remoteEndPoint?: string;
  isActive: boolean;
  nowPlayingItem?: {
    id: string;
    name: string;
    type: string;
    seriesName?: string;
    episodeTitle?: string;
    runTimeTicks?: number;
    primaryImageTag?: string;
  };
  playState?: {
    positionTicks?: number;
    isPaused?: boolean;
    playMethod?: 'DirectPlay' | 'DirectStream' | 'Transcode' | string;
    repeatMode?: string;
  };
  transcodingInfo?: {
    audioCodec?: string;
    videoCodec?: string;
    container?: string;
    isVideoDirect?: boolean;
    isAudioDirect?: boolean;
    bitrate?: number;
    transcodeReasons?: string[];
  };
}

export interface ScheduledTaskInfo {
  id: string;
  name: string;
  state: 'Idle' | 'Cancelling' | 'Running';
  currentProgressPercentage?: number;
  category: string;
  description?: string;
  lastExecutionResult?: {
    startTimeUtc?: string;
    endTimeUtc?: string;
    status?: string;
    name?: string;
  };
}

export interface ActivityLogEntry {
  id: number;
  name: string;
  overview?: string;
  shortOverview?: string;
  type?: string;
  date: string;
  severity?: 'Information' | 'Warning' | 'Error' | string;
}

export interface ServerSystemInfo {
  serverName: string;
  version: string;
  operatingSystem?: string;
  architecture?: string;
  webSocketPortNumber?: number;
  hasPendingRestart?: boolean;
}

export interface ServerVirtualFolder {
  name: string;
  collectionType?: string;
  itemId: string;
  locations: string[];
}

