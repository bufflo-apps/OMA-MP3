// OMA-MP3 v7 layout — 왼쪽 LIBRARY / 가운데 All Albums 그리드 / 오른쪽 Queue / 하단 플레이어 (로컬 전용)
(() => {
'use strict';
const el = id => document.getElementById(id);
const curTrack = () => (typeof tracks !== 'undefined' && cur >= 0) ? tracks[cur] : null;
let coverCache = {}, lastPath = '__', metaCache = {};
let centerMode = 'list', currentView = 'all'; // v0.8.0 가운데는 작은 리스트(기본)/큰 앨범이미지 2가지만

window.showBuffloTab = name => showTab(name);
function showTab(name) {
  document.querySelectorAll('#tabs button').forEach(b => b.classList.toggle('on', b.dataset.tab === name));
  document.querySelectorAll('.tab').forEach(s => s.classList.toggle('on', s.id === 'tab-' + name));
}
function setCenterMode(mode) {
  // v0.8.0: 가운데 그리드는 2가지뿐이다. 'list'=작은 리스트(기본), 'album'=큰 앨범이미지.
  // 옛 'grid'는 album으로, 옛 'browse'(탐색 그리드)는 list로 접는다.
  centerMode = (mode === 'album' || mode === 'grid') ? 'album' : 'list';
  el('album-grid').hidden = centerMode !== 'album';
  const bg = el('browse-grid'); if (bg) bg.hidden = true;
  el('track-grid').hidden = centerMode !== 'list';
  el('view-grid').classList.toggle('on', centerMode === 'album');
  el('view-list').classList.toggle('on', centerMode === 'list');
  document.documentElement.dataset.centerMode = centerMode;
  if (window.refreshGridSizes) setTimeout(window.refreshGridSizes, 0);
  requestAnimationFrame(() => {
    if (centerMode === 'album' && window.renderAlbumGrid) window.renderAlbumGrid();
    if (centerMode === 'list' && window.renderTrackGrid) window.renderTrackGrid();
    if (window.refreshGridSizes) window.refreshGridSizes();
  });
}
window.__bpCenterMode = () => centerMode;
window.__playerSetCenter = (mode, view) => {
  if (view) { currentView = view; markSide(view); }
  setCenterMode(mode);
};
function markSide(v) {
  document.querySelectorAll('#side-menu button, #side-lib button')
    .forEach(b => b.classList.toggle('on', b.dataset.view === v));
  document.querySelectorAll('#top-nav [data-topview]')
    .forEach(b => b.classList.toggle('on', b.dataset.topview === v));
}
function showView(v) {
  showTab('player');
  currentView = v;
  const now = v === 'now';
  el('view-now').hidden = !now;
  el('view-lib').hidden = now;
  markSide(v);
  if (now) { renderNow(true); return; }
  clearAllFilters();
  // v0.8.0: 메뉴를 바꾸면 기본은 무조건 작은 리스트다. 큰 앨범이미지는 토글을 눌렀을 때만.
  if (v === 'all') { viewName = 'Tracks'; }
  if (v === 'albums') { viewName = 'All Albums'; el('sort').value = 'album'; }
  if (v === 'artists') { viewName = 'Artists'; el('sort').value = 'artist'; }
  if (v === 'genres') { viewName = 'Genres'; el('sort').value = 'genre';
    if (window.__bpRefreshGenres) window.__bpRefreshGenres(true);
    const gb = el('genres'); if (gb) gb.classList.remove('collapsed'); }
  if (v === 'fav') { pl = '★ 즐겨찾기'; viewName = 'Favorites'; }
  if (v === 'top') { el('sort').value = 'plays'; viewName = 'Most Played'; }
  if (v === 'recent') { el('sort').value = 'recent'; viewName = 'Recently Played'; }
  const py = el('pill-year'); if (py) py.classList.toggle('on', el('sort').value === 'year');
  setCenterMode('list');
  render();
  if (window.__bpSyncFilterPills) window.__bpSyncFilterPills();
}
// 장르 목록 접기/펼치기 (기본 펼침, 선택은 기억)
(function genreCollapse() {
  const box = el('genres'), btn = el('genre-toggle');
  if (!box || !btn) return;
  const apply = collapsed => {
    box.classList.toggle('collapsed', collapsed);
    btn.setAttribute('aria-expanded', String(!collapsed));
    el('genre-arrow').textContent = collapsed ? '▶ 펼치기' : '▼ 접기';
    try { localStorage.setItem('omamp3-genre-collapsed', collapsed ? '1' : '0'); } catch (e) {}
  };
  let saved = '0';
  try { saved = localStorage.getItem('omamp3-genre-collapsed') || '0'; } catch (e) {}
  apply(saved === '1');
  btn.onclick = () => { apply(!box.classList.contains('collapsed')); if (window.refreshGridSizes) setTimeout(window.refreshGridSizes, 0); };
})();
const sideClick = e => { const b = e.target.closest('[data-view]'); if (b) showView(b.dataset.view); };
el('side-menu').onclick = sideClick;
el('side-lib').onclick = sideClick;
document.querySelectorAll('#top-nav [data-topview]').forEach(b => b.onclick = () => showView(b.dataset.topview));
// 플레이리스트/장르 클릭 시 곡 리스트로 (고른 플레이리스트/장르 유지)
function showLibKeep() {
  showTab('player');
  el('view-now').hidden = true;
  el('view-lib').hidden = false;
  currentView = 'all'; markSide('all'); setCenterMode('list');
  viewName = pl || (genre ? '장르: ' + genre : 'Tracks');
  render();
}
window.__playerShowLibKeep = showLibKeep;
// 검색하면 목록으로 (필터 유지)
el('q').addEventListener('input', () => { if (el('q').value && el('view-lib').hidden && el('tab-player').classList.contains('on')) { el('view-now').hidden=true; el('view-lib').hidden=false; currentView='all'; markSide('all'); setCenterMode('list'); } });

function rowHtml(t, i, right) {
  const on = curTrack() === t ? ' class="on"' : '';
  const fav = state.favorites.includes(t.path);
  return `<div data-path="${esc(t.path)}"${on}><img class="row-cover" data-coverpath="${esc(t.path)}" alt="">` +
    `<span class="row-main"><span class="tt">${esc(t.title)}</span><span class="ta">${esc(right || t.artist || '')}</span></span>` +
    `<button class="row-fav" data-rowfav="${esc(t.path)}" title="즐겨찾기">${fav ? '♥' : '♡'}</button></div>`;
}
function loadRowCovers(root) { if (!root) return; root.querySelectorAll('img[data-coverpath]').forEach(img => window.bindCover(img, img.dataset.coverpath)); }
function bindRows(id) {
  el(id).onclick = e => {
    if (e.target.dataset.rowfav) {
      const p = e.target.dataset.rowfav;
      state.favorites = state.favorites.includes(p)
        ? state.favorites.filter(x => x !== p) : [...state.favorites, p];
      save(); render(); renderNow(true); return;
    }
    const d = e.target.closest('[data-path]'); if (!d) return;
    const t = tracks.find(x => x.path === d.dataset.path); if (t) playTrack(t);
  };
}
['album-tracks', 'artist-top', 'similar-list'].forEach(bindRows);

function coverFor(t, img) { if (!t) { img.removeAttribute('src'); return; } window.bindCover(img, t.path); }

function renderNow(force) {
  const t = curTrack();
  const path = t ? t.path : '';
  if (!force && path === lastPath) { renderQueueSide(); return; }
  lastPath = path;
  if (!t) {
    el('hero-title').textContent = tracks.length ? '곡을 선택하세요' : '음악 폴더를 스캔하세요';
    el('hero-sub').textContent = tracks.length ? tracks.length + '곡 준비됨 — 전체 곡 리스트에서 골라보세요' : '전체 곡 리스트에서 폴더를 스캔하세요';
    el('hero-chips').innerHTML = ''; if (el('hero-meta')) el('hero-meta').textContent = ''; el('album-tracks').innerHTML = ''; el('artist-info').innerHTML = '';
    el('artist-top').innerHTML = ''; el('discography').innerHTML = ''; el('similar-list').innerHTML = '';
    el('q-now').innerHTML = '<b>재생 중인 곡 없음</b><small>앨범을 골라 재생하세요</small>'; el('q-cover').removeAttribute('src'); el('q-format').textContent=''; el('top-now').textContent = '';
    el('now-sub').textContent = ''; renderQueueSide(); return;
  }
  const ext = (t.path.split('.').pop() || '').toUpperCase();
  el('hero-title').textContent = t.title;
  el('hero-sub').textContent = [t.artist, t.album, t.year].filter(Boolean).join(' · ');
  el('hero-chips').innerHTML = [t.genre, ext, mb(t.size), t.track_no ? 'Track ' + t.track_no : '']
    .filter(Boolean).map(c => `<span class="chip">${esc(c)}</span>`).join('');
  el('hero-fav').textContent = state.favorites.includes(t.path) ? '★ 즐겨찾기' : '☆ 즐겨찾기';
  const plays = (state.playCounts || {})[t.path] || 0;
  el('hero-playcount').textContent = plays ? '▶ ' + plays + '회 재생' : '';
  el('now-sub').textContent = [t.artist, t.album].filter(Boolean).join(' · ');
  el('top-now').textContent = '▶ ' + t.title + (t.artist ? ' — ' + t.artist : '');
  el('q-now').innerHTML = `<b>${esc(t.title)}</b><small>${esc(t.artist || '')}</small><small>${esc(t.album || '')}</small><small>${esc(t.year || '')}</small>`;
  el('q-format').textContent = [ext, mb(t.size), t.genre].filter(Boolean).join(' · ');
  coverFor(t, el('hero-cover')); coverFor(t, el('q-cover'));

  const albumTracks = tracks.filter(x => x.album && x.album === t.album && x.artist === t.artist)
    .sort((a, b) => (+a.track_no || 999) - (+b.track_no || 999) || a.title.localeCompare(b.title));
  el('album-tracks').innerHTML = albumTracks.length
    ? albumTracks.map((x, i) => rowHtml(x, i, x.genre)).join('') : '<div>앨범 정보 없음</div>';

  const mine = tracks.filter(x => x.artist && x.artist === t.artist);
  const albums = [...new Set(mine.map(x => x.album).filter(Boolean))];
  const genres = [...new Set(mine.map(x => x.genre).filter(Boolean))];
  const years = mine.map(x => +x.year).filter(Boolean);
  const totalPlays = mine.reduce((s, x) => s + ((state.playCounts || {})[x.path] || 0), 0);
  el('artist-info').innerHTML =
    `<b style="font-size:16px">${esc(t.artist || '아티스트 없음')}</b><br>` +
    `곡 ${mine.length}개 · 앨범 ${albums.length}개` +
    (years.length ? ` · ${Math.min(...years)}–${Math.max(...years)}` : '') +
    (totalPlays ? ` · 총 ${totalPlays}회 재생` : '') + '<br>' +
    genres.map(g => `<span class="chip">${esc(g)}</span>`).join('');
  const top = [...mine].sort((a, b) => ((state.playCounts || {})[b.path] || 0) - ((state.playCounts || {})[a.path] || 0)).slice(0, 5);
  el('artist-top').innerHTML = top.map((x, i) =>
    rowHtml(x, i, ((state.playCounts || {})[x.path] || 0) + '회')).join('');

  el('discography').innerHTML = albums.map(a => {
    const first = mine.find(x => x.album === a);
    const yr = first && first.year ? first.year : '';
    const n = mine.filter(x => x.album === a).length;
    return `<div class="album-card" data-album="${esc(a)}"><img data-cover="${esc(first ? first.path : '')}" alt=""><div>${esc(a)}</div><small>${esc(yr)} · ${n}곡</small></div>`;
  }).join('') || '<div>앨범 없음</div>';
  el('discography').querySelectorAll('img[data-cover]').forEach(img => window.bindCover(img, img.dataset.cover));
  el('discography').onclick = e => {
    const c = e.target.closest('[data-album]'); if (!c) return;
    const alb = c.dataset.album; clearAllFilters(); albumKey = alb + '\0' + (t.artist || ''); viewName = alb; currentView='all'; markSide('all'); el('view-now').hidden=true; el('view-lib').hidden=false; setCenterMode('list'); render();
  };

  const score = x => (x.artist === t.artist ? 3 : 0) + (x.genre && x.genre === t.genre ? 2 : 0)
    + (x.album && x.album === t.album ? 2 : 0);
  const sim = tracks.filter(x => x !== t).map(x => [score(x), x]).filter(x => x[0] > 0)
    .sort((a, b) => b[0] - a[0]).slice(0, 8).map(x => x[1]);
  el('similar-list').innerHTML = sim.map((x, i) => rowHtml(x, i)).join('') || '<div>비슷한 곡 없음</div>';
  renderQueueSide();
}
function renderQueueSide() {
  // v38: 상단 큰 사진 1개 = 지금 재생 곡, 없으면 복원된 이전 Queue 위치 곡.
  // 아래 다음 곡 5개는 queue 그리드가 그린다.
  const q = state.queue || [];
  const ct = curTrack();
  const qpos = window.__bpQueuePos ? window.__bpQueuePos() : -1;
  const total = q.length || view.length;
  const pos = q.length ? qpos + 1 : (ct ? view.indexOf(ct) + 1 : 0);
  el('queue-count').textContent = total ? '(' + Math.max(pos, 0) + '/' + total + ')' : '';
  const topPath = ct ? ct.path : (qpos >= 0 ? q[qpos] : '');
  const top = ct || (topPath
    ? (window.__bpQueueTrack ? window.__bpQueueTrack(topPath)
       : tracks.find(x => x.path === topPath)) : null);
  if (top) {
    el('q-now').innerHTML = '<b>' + esc(top.title || '') + '</b><small>' +
      esc(top.artist || '') + '</small><small>' + esc(top.album || '') + '</small>';
    const ext = (String(top.path || '').split('.').pop() || '').toUpperCase();
    el('q-format').textContent = [ext, top.genre].filter(Boolean).join(' · ');
    coverFor(top, el('q-cover'));
  } else if (!ct) {
    el('q-now').innerHTML = '<b>Queue 비어 있음</b><small>곡 리스트에서 ≣로 추가하세요</small>';
    el('q-cover').removeAttribute('src');
  }
  const qp = el('q-play');
  if (qp) (el('q-play-ic')||qp).textContent = (typeof audio !== 'undefined' && audio.src && !audio.paused) ? '⏸' : '▶';
  if (window.renderQueueGrid) window.renderQueueGrid();
}
window.renderQueueSide = renderQueueSide;
el('hero-fav').onclick = () => {
  const t = curTrack(); if (!t) return;
  state.favorites = state.favorites.includes(t.path)
    ? state.favorites.filter(x => x !== t.path) : [...state.favorites, t.path];
  save(); render(); renderNow(true);
};
el('hero-queue').onclick = () => {
  const t = curTrack(); if (!t) return;
  state.queue = state.queue || []; state.queue.push(t.path); save();
  if (window.renderQueue) renderQueue(); renderQueueSide();
};
setInterval(() => { if (!el('view-now').hidden) renderNow(false); }, 900);
setTimeout(() => renderNow(true), 1200);


// ---------- All Albums / Artists 그리드 (사진 구성) ----------
let gridObserver = null;
function albumGroups() {
  const map = new Map();
  const src = view.length ? view : tracks;
  for (const t of src) {
    const key = currentView === 'artists' ? (t.artist || '아티스트 없음')
      : ((t.album || '앨범 없음') + '\0' + (t.artist || ''));
    if (!map.has(key)) map.set(key, []);
    map.get(key).push(t);
  }
  let groups = [...map.entries()].map(([key, list]) => {
    const first = list[0];
    return { key, list, title: currentView === 'artists' ? key : (first.album || '앨범 없음'),
      artist: first.artist || '', year: first.year || '',
      plays: list.reduce((n, t) => n + ((state.playCounts || {})[t.path] || 0), 0) };
  });
  const key = el('sort').value;
  groups.sort((a, b) => key === 'year' ? String(b.year).localeCompare(String(a.year)) || a.title.localeCompare(b.title)
    : key === 'plays' ? b.plays - a.plays
    : key === 'artist' ? a.artist.localeCompare(b.artist) || a.title.localeCompare(b.title)
    : a.title.localeCompare(b.title));
  return groups;
}
window.renderAlbumGrid = function () {
  const grid = el('album-grid');
  if (!grid || centerMode !== 'album') return;
  const groups = albumGroups();
  el('count').textContent = currentView === 'artists'
    ? groups.length + ' artists · ' + view.length + '곡'
    : groups.length + ' albums · ' + (view.length || tracks.length) + '곡';
  if (!groups.length) {
    grid.innerHTML = '<div class="grid-empty">앨범이 없어요 — ⚙ 설정에서 음악 폴더를 스캔하세요.</div>';
    return;
  }
  // v24: 120개에서 끊지 않고, 스크롤하면 나머지를 이어 붙인다 (앨범 전부 표시)
  grid._groups = groups;
  grid.innerHTML = '';
  let shownCount = 0;
  const tileHtml = (g, i) => `
    <article class="album-tile" data-group="${i}" title="${esc(g.title)}">
      <div class="tile-cover">
        <img class="cover-play" data-coverpath="${esc(g.list[0].path)}" data-tileplay="${i}" title="앨범사진 클릭=재생" alt="" loading="lazy">
        <div class="tile-actions">
          <button data-tilequeue="${i}" title="대기열에 추가">≣</button>
        </div>
      </div>
      <div class="tile-meta"><b>${esc(g.title)}</b><span>${esc(currentView === 'artists' ? g.list.length + '곡' : g.artist)}</span><small>${esc(g.year)} · ${g.list.length}곡</small></div>
    </article>`;
  if (gridObserver) gridObserver.disconnect();
  gridObserver = new IntersectionObserver(entries => {
    for (const en of entries) if (en.isIntersecting) {
      if (en.target.id === 'album-more') { appendChunk(); }
      else { gridObserver.unobserve(en.target); loadRowCovers(en.target); }
    }
  }, { root: el('center'), rootMargin: '600px' });
  function appendChunk() {
    const old = el('album-more'); if (old) old.remove();
    const next = groups.slice(shownCount, shownCount + 240);
    const frag = document.createElement('div');
    frag.innerHTML = next.map((g, j) => tileHtml(g, shownCount + j)).join('');
    const tiles = [...frag.children];
    tiles.forEach(tile => { grid.appendChild(tile); gridObserver.observe(tile); });
    shownCount += next.length;
    if (shownCount < groups.length) {
      const more = document.createElement('div');
      more.id = 'album-more'; more.className = 'grid-note';
      more.textContent = shownCount + ' / ' + groups.length + '개 앨범 표시 중 — 아래로 스크롤하면 더 나와요';
      grid.appendChild(more); gridObserver.observe(more);
    }
  }
  appendChunk();
  const logSig = groups.length + '|' + tracks.length;
  if (window.BPLog && grid._logSig !== logSig) { grid._logSig = logSig; BPLog.info('앨범 목록: ' + groups.length + '개 (곡 ' + (view.length || tracks.length) + '개)'); }
};
el('album-grid').onclick = e => {
  const groups = el('album-grid')._groups || [];
  const playBtn = e.target.closest('[data-tileplay]');
  const queueBtn = e.target.closest('[data-tilequeue]');
  const tile = e.target.closest('[data-group]');
  if (!tile) return;
  const g = groups[+tile.dataset.group]; if (!g) return;
  const ordered = [...g.list].sort((a, b) =>
    (+a.track_no || 999) - (+b.track_no || 999) || a.title.localeCompare(b.title));
  if (playBtn) {
    state.queue = ordered.map(t => t.path); state.queueSource = null; save();
    if (window.renderQueue) renderQueue();
    playTrack(ordered[0]); return;
  }
  if (queueBtn) {
    state.queue = (state.queue || []).concat(ordered.map(t => t.path)); save();
    if (window.renderQueue) renderQueue(); renderQueueSide(); return;
  }
  const keepView = currentView; clearAllFilters();
  if (keepView === 'artists') { artistKey = g.key; viewName = g.key; }
  else { albumKey = g.key; viewName = g.title; }
  currentView = 'all'; markSide('all'); setCenterMode('list'); render();
};
el('view-grid').onclick = () => {
  // 큰 앨범이미지 (가운데 2가지 중 하나). 앨범/아티스트 묶음으로 보여준다.
  if (currentView !== 'albums' && currentView !== 'artists') currentView = 'albums';
  markSide(currentView); showTab('player');
  el('view-now').hidden = true; el('view-lib').hidden = false;
  setCenterMode('album'); render();
};
el('view-list').onclick = () => { showTab('player'); setCenterMode('list'); render(); };
// 연도 버튼: 켜면 연도순(최신 먼저) 작은 리스트, 다시 누르면 앨범순으로 돌아간다.
el('pill-year').onclick = () => {
  const on = el('sort').value !== 'year';
  el('sort').value = on ? 'year' : 'order';
  el('pill-year').classList.toggle('on', on);
  showTab('player'); el('view-now').hidden = true; el('view-lib').hidden = false;
  setCenterMode('list');
  render();
  if (typeof pl !== 'undefined' && pl && window.__bpSyncQueueToPlaylist)
    window.__bpSyncQueueToPlaylist(tracks[cur] ? tracks[cur].path : '');
  if (window.__bpLog) window.__bpLog('정보', on ? '연도순 정렬 (최신 연도 먼저, 연도 없는 곡은 뒤로)' : '연도순 해제 · 목록순');
};
// 장르 버튼: 2단 디렉토리·장르 열의 장르 목록을 펼치고 강제로 다시 채운다.
el('pill-genre').onclick = () => {
  const box = el('genres');
  if (window.__bpRefreshGenres) window.__bpRefreshGenres(true);
  if (box) {
    box.hidden = false; box.classList.remove('collapsed');
    const gt = el('genre-toggle');
    if (gt) { gt.hidden = false; gt.setAttribute('aria-expanded', 'true'); }
    const ga = el('genre-arrow'); if (ga) ga.textContent = '▼ 접기';
    box.scrollIntoView({ behavior: 'smooth', block: 'center' });
    box.classList.add('flash'); setTimeout(() => box.classList.remove('flash'), 900);
  }
  el('pill-genre').classList.toggle('on', !!genre);
};
// 즐겨찾기/무손실/컴필레이션 토글 필터 (가운데 리스트에 적용).
function applyFilterPills() {
  if (window.__bpSyncFilterPills) window.__bpSyncFilterPills();
  render();
}
window.__bpApplyFilterPills = applyFilterPills;
el('pill-fav').onclick = () => {
  if (pl === '★ 즐겨찾기') { pl = null; favOnly = false; viewName = 'Tracks'; currentView = 'all'; markSide('all'); }
  else favOnly = !favOnly;
  applyFilterPills();
};
el('pill-lossless').onclick = () => { losslessOnly = !losslessOnly; applyFilterPills(); };
el('pill-comp').onclick = () => { compilationOnly = !compilationOnly; applyFilterPills(); };
el('pill-multi').onclick = e => {
  const on = document.body.classList.toggle('multi');
  e.currentTarget.classList.toggle('on', on);
  if (on && centerMode !== 'list') { currentView = 'all'; setCenterMode('list'); render(); }
};
// Queue 상단 버튼들
el('q-shuffle').onclick = () => el('shuffle').click();
el('q-repeat').onclick = () => el('repeat').click();
el('q-loop').onclick = () => el('repeat').click();
el('q-prev').onclick = () => el('prev').click();
if (el('q-play')) el('q-play').onclick = () => { el('play').click(); setTimeout(renderQueueSide, 300); };
el('q-next').onclick = () => el('next').click();
el('q-clear2').onclick = () => { const b = el('q-clear'); if (b) b.click(); renderQueueSide(); };
el('q-save2').onclick = () => { const b = el('q-save'); if (b) b.click(); };
el('q-similar').onclick = () => { const b = el('similar-btn'); if (b) b.click(); renderQueueSide(); };
// SYSTEM / 상단 버튼
// v0.8.0: Statistics/Settings는 왼쪽 메뉴에서 빼고 ⚙ 설정팝업 안으로 옮겼다.
// 그 자리에는 스마트리스트·동적리스트·유사곡 메뉴가 들어간다 (동작은 app.js __bpSmartMenu).
window.__bpFillStats = function () {
  const body = el('settings-stats-body'); if (!body) return;
  const albums = new Set(tracks.map(t => (t.album || '') + '\0' + (t.artist || ''))).size;
  const artists = new Set(tracks.map(t => t.artist).filter(Boolean)).size;
  const genres = new Set();
  tracks.forEach(t => String(t.genre || '').split(/[;,]/).forEach(g => { g = g.trim(); if (g) genres.add(g); }));
  const plays = Object.values(state.playCounts || {}).reduce((a, b) => a + b, 0);
  body.innerHTML =
    '곡 <b>' + tracks.length + '</b> · 앨범 <b>' + albums + '</b> · 아티스트 <b>' + artists + '</b> · 장르 <b>' + genres.size + '</b><br>' +
    '즐겨찾기 ' + state.favorites.length + ' · 플레이리스트 ' + Object.keys(state.playlists || {}).length +
    ' · 스마트리스트 ' + Object.keys(state.smart || {}).length + ' · Queue ' + (state.queue || []).length + '곡<br>' +
    '총 재생 ' + plays + '회';
};
const statsRefresh = el('settings-stats-refresh');
if (statsRefresh) statsRefresh.onclick = () => window.__bpFillStats();
const smartMenu = el('side-smart-menu');
if (smartMenu) smartMenu.onclick = e => {
  const b = e.target.closest('[data-smart-menu]'); if (!b) return;
  document.querySelectorAll('#side-smart-menu button').forEach(x =>
    x.classList.toggle('on', x === b));
  if (window.__bpSmartMenu) window.__bpSmartMenu(b.dataset.smartMenu);
};
if (el('top-orbit')) el('top-orbit').onclick = () => showView('now');
// 첫 화면 기본은 무조건 작은 리스트 (큰 앨범이미지는 토글로만)
setCenterMode('list');
setTimeout(() => { setCenterMode('list'); render(); }, 900);

})();
