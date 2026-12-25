// OMA-MP3 v7 — m3u 내보내기·가져오기 (로컬 전용)
(function () {
  const invoke = () => window.__TAURI__.core.invoke;
  const el = id => document.getElementById(id);

  document.addEventListener('DOMContentLoaded', () => {
    // m3u 내보내기: 지금 보이는 재생목록(view) 곡 경로를 파일로 쓴다.
    const bExp = el('mp3-m3u-export');
    if (bExp) bExp.onclick = async () => {
      const path = (el('mp3-m3u-path') ? el('mp3-m3u-path').value : '').trim();
      const box = el('mp3-m3u-status');
      if (!path) { if (box) box.textContent = 'm3u 파일 경로를 먼저 적어주세요. (예: /home/z/음악/목록.m3u)'; return; }
      const list = (typeof view !== 'undefined' && view.length ? view
        : (typeof localTracks !== 'undefined' ? localTracks : []))
        .filter(t => t.path && !String(t.path).includes('://'));
      const lines = ['#EXTM3U'];
      list.forEach(t => {
        lines.push('#EXTINF:' + Math.round(t.duration || -1) + ','
          + [t.artist, t.title].filter(Boolean).join(' - '));
        lines.push(t.path);
      });
      try {
        const msg = await invoke()('export_text', { path, content: lines.join('\n') + '\n' });
        if (box) box.textContent = msg + ' (' + list.length + '곡)';
      } catch (e) { if (box) box.textContent = 'm3u 내보내기 실패: ' + e; }
    };
    // m3u 가져오기: 로컬 경로 목록을 새 플레이리스트로 만든다.
    const bImp = el('mp3-m3u-import');
    if (bImp) bImp.onclick = async () => {
      const path = (el('mp3-m3u-path') ? el('mp3-m3u-path').value : '').trim();
      const box = el('mp3-m3u-status');
      if (!path) { if (box) box.textContent = '가져올 m3u 파일 경로를 먼저 적어주세요.'; return; }
      try {
        const r = await invoke()('import_m3u', { path });
        const name = path.split('/').pop().replace(/\.m3u8?$/i, '') || '가져온 목록';
        if (typeof state !== 'undefined') {
          state.playlists = state.playlists || {};
          state.playlists[name] = [...new Set(r.paths || [])];
          if (window.__bpSaveNow) window.__bpSaveNow();
          if (typeof render === 'function') render();
        }
        if (box) box.textContent = '플레이리스트 "' + name + '" 가져왔어요 (' + (r.count || 0) + '곡). 왼쪽 플레이리스트에서 고르세요.';
      } catch (e) { if (box) box.textContent = 'm3u 가져오기 실패: ' + e; }
    };
  });
})();
