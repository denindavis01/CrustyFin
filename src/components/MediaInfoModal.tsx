import React from 'react';
import { X, HardDrive, Film, Volume2, Subtitles, Copy, Check, FileVideo, Layers, Info } from 'lucide-react';
import { MediaItem, MediaSourceItem } from '../types/media';

interface MediaInfoModalProps {
  media: MediaItem;
  isOpen: boolean;
  onClose: () => void;
}

function formatBytes(bytes?: number): string {
  if (!bytes || bytes <= 0) return 'Unknown size';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(2)} ${units[idx]}`;
}

function formatBitrate(bps?: number): string {
  if (!bps || bps <= 0) return 'Variable';
  if (bps >= 1_000_000) {
    return `${(bps / 1_000_000).toFixed(1)} Mbps`;
  }
  return `${Math.round(bps / 1_000)} kbps`;
}

export const MediaInfoModal: React.FC<MediaInfoModalProps> = ({
  media,
  isOpen,
  onClose,
}) => {
  const [copiedPath, setCopiedPath] = React.useState(false);

  if (!isOpen) return null;

  const sources: MediaSourceItem[] = media.mediaSources || [];
  const primarySource: MediaSourceItem | undefined = sources[0];
  const streams = primarySource?.mediaStreams || media.mediaStreams || [];

  const videoStreams = streams.filter((s) => s.type === 'Video');
  const audioStreams = streams.filter((s) => s.type === 'Audio');
  const subtitleStreams = streams.filter((s) => s.type === 'Subtitle');

  const filePath = primarySource?.path;

  const handleCopyPath = () => {
    if (!filePath) return;
    navigator.clipboard.writeText(filePath);
    setCopiedPath(true);
    setTimeout(() => setCopiedPath(false), 2000);
  };

  return (
    <div className="fixed inset-0 z-[110] flex items-center justify-center p-3 sm:p-6 bg-black/85 backdrop-blur-md animate-in fade-in duration-150">
      <div className="relative w-full max-w-3xl max-h-[90vh] flex flex-col rounded-2xl bg-[#121216] border border-white/10 shadow-2xl overflow-hidden text-white">
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/10 bg-[#15151B] shrink-0">
          <div className="flex items-center gap-3">
            <div className="w-8 h-8 rounded-xl bg-white/10 flex items-center justify-center text-white">
              <Info className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-base font-bold text-white tracking-tight flex items-center gap-2">
                <span>Media Info</span>
                {primarySource?.container && (
                  <span className="px-2 py-0.5 rounded text-[10px] font-mono font-bold bg-white/10 text-zinc-300 border border-white/10 uppercase">
                    {primarySource.container}
                  </span>
                )}
              </h2>
              <p className="text-xs text-zinc-400 truncate max-w-sm sm:max-w-md">
                {media.seriesTitle ? `${media.seriesTitle} - ` : ''}
                {media.title} {media.year ? `(${media.year})` : ''}
              </p>
            </div>
          </div>

          <button
            onClick={onClose}
            className="p-1.5 rounded-full hover:bg-white/10 text-zinc-400 hover:text-white transition-colors cursor-pointer"
            title="Close"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Modal Body */}
        <div className="flex-1 overflow-y-auto p-6 flex flex-col gap-6 no-scrollbar text-xs">
          {/* File Overview Card */}
          <div className="p-4 rounded-xl bg-[#181820] border border-white/10 flex flex-col gap-3">
            <div className="flex items-center justify-between border-b border-white/5 pb-2.5">
              <span className="font-semibold text-zinc-300 uppercase tracking-wider text-[11px] flex items-center gap-2">
                <HardDrive className="w-3.5 h-3.5 text-zinc-400" />
                <span>File Specifications</span>
              </span>
              <div className="flex items-center gap-3 font-mono text-[11px] text-zinc-300">
                {primarySource?.size && (
                  <span>
                    Size: <strong className="text-white">{formatBytes(primarySource.size)}</strong>
                  </span>
                )}
                {primarySource?.bitrate && (
                  <span>
                    Bitrate: <strong className="text-white">{formatBitrate(primarySource.bitrate)}</strong>
                  </span>
                )}
              </div>
            </div>

            {filePath && (
              <div className="flex items-start justify-between gap-3 pt-1">
                <div className="flex flex-col gap-1 min-w-0">
                  <span className="text-[10px] font-mono text-zinc-500 uppercase tracking-wider">
                    Server Path
                  </span>
                  <span className="font-mono text-[11px] text-zinc-300 break-all select-all">
                    {filePath}
                  </span>
                </div>
                <button
                  onClick={handleCopyPath}
                  className="p-1.5 rounded-lg bg-white/5 hover:bg-white/15 text-zinc-400 hover:text-white transition-colors shrink-0 cursor-pointer"
                  title="Copy file path"
                >
                  {copiedPath ? (
                    <Check className="w-3.5 h-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="w-3.5 h-3.5" />
                  )}
                </button>
              </div>
            )}
          </div>

          {/* Video Streams */}
          {videoStreams.length > 0 && (
            <div className="flex flex-col gap-3">
              <span className="font-semibold text-zinc-400 uppercase tracking-wider text-[11px] flex items-center gap-2">
                <Film className="w-3.5 h-3.5 text-zinc-400" />
                <span>Video Streams ({videoStreams.length})</span>
              </span>

              <div className="grid grid-cols-1 gap-2.5">
                {videoStreams.map((v, i) => (
                  <div
                    key={v.index ?? i}
                    className="p-3.5 rounded-xl bg-[#181820] border border-white/5 flex flex-col gap-2"
                  >
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2">
                        <span className="px-2 py-0.5 rounded text-[10px] font-mono font-bold bg-white/10 text-white uppercase">
                          #{v.index} {v.codec}
                        </span>
                        {v.isDefault && (
                          <span className="px-1.5 py-0.5 rounded text-[9px] font-mono bg-emerald-500/20 text-emerald-300 border border-emerald-500/30">
                            Default
                          </span>
                        )}
                      </div>
                      {v.width && v.height && (
                        <span className="font-mono text-[11px] text-zinc-300">
                          {v.width} × {v.height} ({media.resolution})
                        </span>
                      )}
                    </div>

                    <div className="flex items-center gap-4 text-[11px] text-zinc-400 font-mono flex-wrap">
                      {v.displayTitle && (
                        <span>Title: <span className="text-zinc-200">{v.displayTitle}</span></span>
                      )}
                      {v.bitRate && (
                        <span>Bitrate: <span className="text-zinc-200">{formatBitrate(v.bitRate)}</span></span>
                      )}
                      {v.language && (
                        <span>Language: <span className="text-zinc-200 uppercase">{v.language}</span></span>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Audio Streams */}
          {audioStreams.length > 0 && (
            <div className="flex flex-col gap-3">
              <span className="font-semibold text-zinc-400 uppercase tracking-wider text-[11px] flex items-center gap-2">
                <Volume2 className="w-3.5 h-3.5 text-zinc-400" />
                <span>Audio Tracks ({audioStreams.length})</span>
              </span>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                {audioStreams.map((a, i) => (
                  <div
                    key={a.index ?? i}
                    className="p-3.5 rounded-xl bg-[#181820] border border-white/5 flex flex-col justify-between gap-2"
                  >
                    <div className="flex items-center justify-between">
                      <div className="flex items-center gap-2">
                        <span className="px-2 py-0.5 rounded text-[10px] font-mono font-bold bg-white/10 text-white uppercase">
                          #{a.index} {a.codec}
                        </span>
                        {a.isDefault && (
                          <span className="px-1.5 py-0.5 rounded text-[9px] font-mono bg-emerald-500/20 text-emerald-300 border border-emerald-500/30">
                            Default
                          </span>
                        )}
                      </div>
                      {a.channels && (
                        <span className="font-mono text-[11px] text-zinc-300">
                          {a.channels === 6 ? '5.1' : a.channels === 8 ? '7.1' : a.channels === 2 ? 'Stereo' : `${a.channels}ch`}
                        </span>
                      )}
                    </div>

                    <div className="flex flex-col gap-0.5 text-[11px] text-zinc-400 font-mono">
                      <div className="text-white font-sans font-medium truncate">
                        {a.displayTitle || a.title || a.language || 'Audio Track'}
                      </div>
                      <div className="flex items-center gap-2 text-[10px] text-zinc-400">
                        {a.language && <span className="uppercase">{a.language}</span>}
                        {a.channelLayout && <span>• {a.channelLayout}</span>}
                        {a.bitRate && <span>• {formatBitrate(a.bitRate)}</span>}
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Subtitle Streams */}
          {subtitleStreams.length > 0 && (
            <div className="flex flex-col gap-3">
              <span className="font-semibold text-zinc-400 uppercase tracking-wider text-[11px] flex items-center gap-2">
                <Subtitles className="w-3.5 h-3.5 text-zinc-400" />
                <span>Subtitles ({subtitleStreams.length})</span>
              </span>

              <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2.5">
                {subtitleStreams.map((sub, i) => (
                  <div
                    key={sub.index ?? i}
                    className="p-3 rounded-xl bg-[#181820] border border-white/5 flex items-center justify-between gap-2"
                  >
                    <div className="flex flex-col min-w-0">
                      <span className="text-white font-medium truncate text-xs">
                        {sub.displayTitle || sub.title || sub.language || 'Subtitle'}
                      </span>
                      <div className="flex items-center gap-1.5 text-[10px] font-mono text-zinc-400 mt-0.5">
                        <span className="uppercase">{sub.codec || 'SUB'}</span>
                        {sub.language && <span>• {sub.language.toUpperCase()}</span>}
                      </div>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      {sub.isDefault && (
                        <span className="px-1.5 py-0.5 rounded text-[9px] font-mono bg-emerald-500/20 text-emerald-300 border border-emerald-500/30">
                          Def
                        </span>
                      )}
                      {sub.isForced && (
                        <span className="px-1.5 py-0.5 rounded text-[9px] font-mono bg-amber-500/20 text-amber-300 border border-amber-500/30">
                          Forced
                        </span>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

export default MediaInfoModal;
