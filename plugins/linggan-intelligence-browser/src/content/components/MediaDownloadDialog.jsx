import React, { useEffect, useMemo, useState } from 'react';
import { mountDialog, unmountDialog, NEO_OVERLAY_STYLE, NEO_PANEL_STYLE } from './dialogShared.js';
import NeoSelect from '../../shared/NeoSelect.jsx';
import {
  MEDIA_NAMING_PRESETS,
  readMediaNamingTemplate,
  renderMediaNamingPattern,
  writeMediaNamingTemplate,
} from '../../shared/mediaNaming.js';

const PANEL_STYLE = {
  ...NEO_PANEL_STYLE, boxSizing: 'border-box', color: '#121212', textAlign: 'left',
  background: '#fff8da', maxWidth: '440px', padding: '20px',
  maxHeight: 'calc(100vh - 32px)', overflowY: 'auto',
};

function hasValue(value) {
  if (Array.isArray(value)) return value.some(hasValue);
  if (value && typeof value === 'object') {
    return [
      value.urlDefault,
      value.url_default,
      value.url,
      value.src,
      value.href,
      value.masterUrl,
      value.master_url,
      value.candidates,
      value.streams,
    ].some(hasValue);
  }
  return Boolean(String(value || '').trim()) && !String(value).startsWith('blob:');
}

function getMediaOptions(note, mediaCount, noteType) {
  if (!note || typeof note !== 'object') {
    return [{
      value: 'all',
      label: noteType === 'video' ? '下载视频' : '下载所有图片',
      count: Number(mediaCount || 0),
    }].filter((item) => item.count > 0);
  }

  const imageCount = Array.isArray(note.imageCandidates) && note.imageCandidates.length > 0
    ? note.imageCandidates.filter(hasValue).length
    : (Array.isArray(note.images) ? note.images.filter(hasValue).length : 0);
  const liveCount = Array.isArray(note.livePhotoStreams) ? note.livePhotoStreams.filter(hasValue).length : 0;
  const hasVideo = hasValue([note.videoStreams, note.videoDownloadUrl, note.videoPlayUrl, note.video]);
  const hasAudio = hasValue([note.audioUrl, note.musicUrl, note.audioDownloadUrl]);
  const isVideoNote = String(note.type || '').trim() === 'video' || hasVideo;
  const hasCover = hasValue([
    note.cover,
    note.coverImg,
    note.coverUrl,
    note.thumbnail,
    Array.isArray(note.images) ? note.images[0] : '',
    Array.isArray(note.imageCandidates) ? note.imageCandidates[0] : '',
  ]);

  const options = [];
  if (hasCover) options.push({ value: 'cover', label: '下载封面', count: 1 });
  if (imageCount > 0 && (!isVideoNote || imageCount > 1)) {
    options.push({ value: 'images', label: '下载所有图片', count: imageCount });
  }
  if (liveCount > 0) options.push({ value: 'live', label: '下载 Live', count: liveCount });
  if (hasVideo) options.push({ value: 'video', label: '下载视频', count: 1 });
  if (hasAudio) options.push({ value: 'audio', label: '下载原声音频', count: 1 });
  return options;
}

function countSelectedMedia(options, selected) {
  const hasImages = selected.has('images');
  return options
    .filter((item) => !(item.value === 'cover' && hasImages))
    .filter((item) => selected.has(item.value))
    .reduce((total, item) => total + Number(item.count || 0), 0);
}

function MediaDownloadDialog({ note, mediaCount, noteType, onResolve }) {
  const options = useMemo(() => getMediaOptions(note, mediaCount, noteType), [note, mediaCount, noteType]);
  const [selected, setSelected] = useState(() => new Set(options.map((item) => item.value)));
  const [namingTemplate, setNamingTemplate] = useState(() => readMediaNamingTemplate());
  const selectedCount = countSelectedMedia(options, selected);
  const totalCount = countSelectedMedia(options, new Set(options.map((item) => item.value)));
  const previewName = useMemo(
    () => renderMediaNamingPattern(note || { noteId: 'demo', title: '作品标题' }, namingTemplate),
    [note, namingTemplate],
  );

  useEffect(() => {
    const handleKey = (e) => {
      if (e.key === 'Escape') onResolve(false);
    };
    document.addEventListener('keydown', handleKey);
    return () => document.removeEventListener('keydown', handleKey);
  }, [onResolve]);

  const toggle = (value) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(value)) next.delete(value);
      else next.add(value);
      return next;
    });
  };

  const handleNamingChange = (nextTpl) => {
    setNamingTemplate(writeMediaNamingTemplate(nextTpl));
  };

  const submit = () => {
    const mediaTypes = options.filter((item) => selected.has(item.value)).map((item) => item.value);
    if (mediaTypes.length === 0) return;
    onResolve({ mediaTypes, count: selectedCount, namingTemplate });
  };

  return (
    <div style={NEO_OVERLAY_STYLE} onClick={(e) => { if (e.target === e.currentTarget) onResolve(false); }}>
      <div style={PANEL_STYLE} role="dialog" aria-modal="true">
        <div style={{ fontSize: '20px', fontWeight: 900, color: '#121212', marginBottom: '6px' }}>下载媒体</div>
        <div style={{ fontSize: '13px', fontWeight: 700, color: '#444', marginBottom: '14px', fontVariantNumeric: 'tabular-nums' }}>
          {note?.type === 'video' && !options.some((option) => option.value === 'video')
            ? '当前未读到可保存的视频链接。' : ''}
          {totalCount ? `已选 ${selectedCount} / ${totalCount} 个文件` : '暂未读取到媒体，请等图片加载或播放视频后重试。'}
        </div>
        <div style={{ display: 'grid', gap: '8px', marginBottom: '14px' }}>
          {options.map((item) => {
            const checked = selected.has(item.value);
            return (
              <label
                key={item.value}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '10px',
                  padding: '9px 12px',
                  border: `1.5px solid ${checked ? '#121212' : 'rgba(18,18,18,0.22)'}`,
                  borderRadius: '10px',
                  cursor: 'pointer',
                  background: checked ? '#fffdf7' : 'rgba(255,253,247,0.6)',
                }}
              >
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={() => toggle(item.value)}
                  style={{ width: '16px', height: '16px', accentColor: '#121212' }}
                />
                <span style={{ flex: 1, fontSize: '14px', color: '#121212', fontWeight: 800 }}>{item.label}</span>
                <span style={{ fontSize: '12px', fontWeight: 800, color: '#555', fontVariantNumeric: 'tabular-nums' }}>{item.count} 个</span>
              </label>
            );
          })}
        </div>
        {totalCount > 0 && (
          <div style={{ display: 'grid', gap: '6px', marginBottom: '16px', paddingTop: '10px', borderTop: '1px solid rgba(18,18,18,0.14)' }}>
            <div style={{ fontSize: '12px', fontWeight: 800, color: '#121212' }}>文件命名模板</div>
            <NeoSelect
              ariaLabel="文件命名模板"
              compact
              value={namingTemplate}
              options={MEDIA_NAMING_PRESETS}
              onChange={handleNamingChange}
            />
            <div style={{ fontSize: '11px', fontWeight: 700, color: '#555', wordBreak: 'break-all' }}>
              预览：{previewName}
            </div>
          </div>
        )}
        <div style={{ display: 'flex', gap: '10px', justifyContent: 'flex-end' }}>
          <button
            type="button"
            onClick={() => onResolve(false)}
            style={{
              background: '#fffdf7',
              color: '#121212',
              flex: 1, border: '2px solid #121212', boxShadow: '2px 2px 0 #121212',
              borderRadius: '10px',
              padding: '10px 20px',
              fontSize: '14px',
              fontWeight: 800,
              cursor: 'pointer',
            }}
          >
            取消
          </button>
          <button
            type="button"
            onClick={submit}
            disabled={selectedCount === 0}
            style={{
              background: selectedCount === 0 ? '#d8d8d8' : '#3bb8d8',
              color: '#121212',
              flex: 1, border: '2px solid #121212', boxShadow: '2px 2px 0 #121212',
              borderRadius: '10px',
              padding: '10px 20px',
              fontSize: '14px',
              fontWeight: 900,
              cursor: selectedCount === 0 ? 'not-allowed' : 'pointer',
            }}
          >
            下载选中
          </button>
        </div>
      </div>
    </div>
  );
}

export function showMediaDownloadDialog(noteOrCount, noteType) {
  return new Promise((resolve) => {
    const note = noteOrCount && typeof noteOrCount === 'object' ? noteOrCount : null;
    const mediaCount = note ? 0 : Number(noteOrCount || 0);
    const handleResolve = (result) => {
      unmountDialog(container);
      resolve(result);
    };

    const { container } = mountDialog('lgboom-limit-overlay', <MediaDownloadDialog note={note} mediaCount={mediaCount} noteType={noteType} onResolve={handleResolve} />);
  });
}
