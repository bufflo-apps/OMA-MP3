// OMA-MP3 v6 병합 복구 — v4 내장 서버 + m3u (Sonic 화면 위에 얹음)
// 내장 서버는 자동으로 켜지지 않는다. [▶ 내장 서버 시작]을 눌러야 켜지고,
// 비밀번호·토큰 없이 http://127.0.0.1:4224 로 공유한다.
// [집 안 네트워크]를 켜면 0.0.0.0으로 열어 집 안 다른 기기에서도 접속된다
// (기본 꺼짐 = 이 컴퓨터만).
(function () {
  const invoke = () => window.__TAURI__.core.invoke;
  const el = id => document.getElementById(id);
  let running = false;

  function paint(st) {
    running = !!(st && st.running);
    const url = (st && st.url) || 'http://127.0.0.1:4224';
    const txt = running
      ? '켜짐 · ' + url + ' · 곡 ' + (st.tracks || 0) + '개'
        + (st.lan ? ' · 집 안 네트워크 열림' : ' · 이 컴퓨터만')
        + ' · 비밀번호 없음'
      : '꺼짐 · [▶ 내장 서버 시작]을 누르면 ' + url + ' 로 공유해요 (비밀번호 없음)';
    const box = el('mp3-server-status');
    if (box) box.textContent = txt;
    const top = el('mp3-server-top');
    if (top) {
      top.innerHTML = running
        ? '<span class="ic">■</span>서버 중지'
        : '<span class="ic">▶</span>내장 서버';
      top.title = running
        ? '내장 서버 켜짐: ' + url + ' (누르면 중지)'
        : '내장 서버 시작: 스캔된 음악 폴더를 ' + url + ' OpenSubsonic으로 공유 (비밀번호 없음, 버튼으로만 켜짐)';
    }
  }

  async function refresh() {
    try { paint(await invoke()('mp3_server_status')); }
    catch (e) { paint(null); }
  }

  async function start() {
    const folder = (el('folder') ? el('folder').value : '').trim()
      || (typeof state !== 'undefined' ? (state.folder || '') : '');
    const lan = !!(el('mp3-server-lan') && el('mp3-server-lan').checked);
    const box = el('mp3-server-status');
    if (box) box.textContent = '내장 서버 시작 중…';
    try {
      const st = await invoke()('mp3_server_start', {
        folder,
        lan,
        tracksJson: JSON.stringify(typeof localTracks !== 'undefined' ? localTracks : []),
        playlistsJson: JSON.stringify(typeof state !== 'undefined' ? (state.playlists || {}) : {}),
        favoritesJson: JSON.stringify(typeof state !== 'undefined' ? (state.favorites || []) : []),
      });
      paint(st);
      if (window.__bpLog) window.__bpLog('정보', '내장 서버 시작: ' + st.url + ' 곡 ' + st.tracks + '개' + (st.lan ? ' (집 안 네트워크)' : ''));
    } catch (e) {
      if (box) box.textContent = '내장 서버 시작 실패: ' + e;
      if (window.__bpLog) window.__bpLog('오류', '내장 서버 시작 실패: ' + e);
      refresh();
    }
  }

  async function stop() {
    try {
      const st = await invoke()('mp3_server_stop');
      // 서버에서 별표 친 즐겨찾기를 화면 상태에 되돌린다.
      if (Array.isArray(st.favorites) && typeof state !== 'undefined') {
        const before = (state.favorites || []).length;
        state.favorites = [...new Set([...(state.favorites || []), ...st.favorites])];
        if (state.favorites.length !== before && window.__bpSaveNow) window.__bpSaveNow();
      }
      paint(st);
    } catch (e) { refresh(); }
  }

  function toggle() { return running ? stop() : start(); }

  document.addEventListener('DOMContentLoaded', () => {
    const bStart = el('mp3-server-start');
    if (bStart) bStart.onclick = start;
    const bStop = el('mp3-server-stop');
    if (bStop) bStop.onclick = stop;
    const bTop = el('mp3-server-top');
    if (bTop) bTop.onclick = toggle;
    const bWeb = el('mp3-server-web');
    if (bWeb) bWeb.onclick = async () => {
      try { await invoke()('mp3_server_open_web'); }
      catch (e) { const box = el('mp3-server-status'); if (box) box.textContent = String(e); }
    };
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
    // m3u 가져오기: 경로 목록을 새 플레이리스트로 만든다.
    const bImp = el('mp3-m3u-import');
    if (bImp) bImp.onclick = async () => {
      const path = (el('mp3-m3u-path') ? el('mp3-m3u-path').value : '').trim();
      const box = el('mp3-m3u-status');
      if (!path) { if (box) box.textContent = '가져올 m3u 파일 경로를 먼저 적어주세요.'; return; }
      try {
        const r = await invoke()('mp3_import_m3u', { path });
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
    refresh();
  });

  window.__mp3Server = { start, stop, toggle, refresh };
})();
