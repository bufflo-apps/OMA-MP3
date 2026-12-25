// OMA-MP3 v7 — 가운데 라이브러리/재생목록 탭 스위칭 + 오른쪽 재생 앨범사진 (로컬 전용)
(() => {
'use strict';
const el = id => document.getElementById(id);
let centerTab = 'library';   // 'library' | 'playlist'
window.__bpCenterTab = () => centerTab;

function markTabs() {
  document.querySelectorAll('#center-tabs [data-center-tab]').forEach(b =>
    b.classList.toggle('on', b.dataset.centerTab === centerTab));
}
function showLocalLibrary() {
  if (window.showBuffloTab) window.showBuffloTab('player');
  const now = el('view-now'), lib = el('view-lib');
  if (now) now.hidden = true;
  if (lib) lib.hidden = false;
  clearAllFilters();
  viewName = 'Tracks';
  if (window.__playerSetCenter) window.__playerSetCenter('list', 'all');
  render();
  if (window.__bpRefreshGenres) window.__bpRefreshGenres(false);
}
function showLocalPlaylist() {
  if (window.showBuffloTab) window.showBuffloTab('player');
  const now = el('view-now'), lib = el('view-lib');
  if (now) now.hidden = true;
  if (lib) lib.hidden = false;
  const names = Object.keys(state.playlists || {});
  if (!pl || pl === '★ 즐겨찾기' || !names.includes(pl)) {
    pl = names.length ? names[0] : '(재생목록 없음)';
  }
  genre = ''; albumKey = ''; artistKey = ''; dirKey = '';
  viewName = pl;
  const so = el('sort'); if (so && names.includes(pl)) so.value = 'order';
  if (window.__playerSetCenter) window.__playerSetCenter('list', 'all');
  render();
  if (names.includes(pl) && window.__bpSyncQueueToPlaylist)
    window.__bpSyncQueueToPlaylist();
  const c = el('count');
  if (!names.length) {
    if (c) c.textContent = '재생목록이 없어요 — 곡 행 우클릭 [플레이리스트에 추가]로 만드세요. (스마트리스트·동적리스트·유사곡 메뉴로도 만들 수 있어요)';
  } else if (c && !(state.playlists[pl] || []).length) {
    c.textContent = '재생목록 "' + pl + '"에 곡이 없어요 — 라이브러리에서 곡을 골라 추가하세요.';
  }
}
function setCenterTab(tab, keepFilters) {
  centerTab = tab === 'playlist' ? 'playlist' : 'library';
  markTabs();
  if (centerTab === 'playlist') showLocalPlaylist();
  else if (keepFilters) {
    if (window.showBuffloTab) window.showBuffloTab('player');
    const now = el('view-now'), lib = el('view-lib');
    if (now) now.hidden = true;
    if (lib) lib.hidden = false;
    render();
  } else showLocalLibrary();
  if (window.refreshGridSizes) setTimeout(window.refreshGridSizes, 60);
}
window.__bpSetCenterTab = setCenterTab;

document.querySelectorAll('#center-tabs [data-center-tab]').forEach(b =>
  b.onclick = () => setCenterTab(b.dataset.centerTab));

// 왼쪽 플레이리스트를 고르면 가운데 탭도 재생목록으로, 전체 곡이면 라이브러리로 맞춘다
const plsBox = el('pls');
if (plsBox) plsBox.addEventListener('click', () => {
  setTimeout(() => {
    centerTab = (typeof pl !== 'undefined' && pl && pl !== '★ 즐겨찾기') ? 'playlist' : 'library';
    markTabs();
  }, 80);
}, true);

// ---------- 오른쪽 재생중 앨범사진: 시작할 때도 나오게 ----------
function topTrack() {
  try {
    if (typeof tracks !== 'undefined' && cur >= 0 && tracks[cur]) return tracks[cur];
    const q = (typeof state !== 'undefined' && state.queue) || [];
    if (!q.length) return null;
    const pos = window.__bpQueuePos ? window.__bpQueuePos() : 0;
    const path = q[Math.min(Math.max(pos, 0), q.length - 1)];
    if (!path) return null;
    return window.__bpQueueTrack ? window.__bpQueueTrack(path) : { path };
  } catch (e) { return null; }
}
function ensureRightCover() {
  const img = el('q-cover');
  if (!img) return;
  const t = topTrack();
  if (!t || !t.path) return;
  const has = img.getAttribute('src') && img.naturalWidth > 0;
  if (has && img.dataset.coverPath === t.path) return;
  if (img.dataset.coverPath !== t.path) {
    img.dataset.coverPath = t.path;
    img.dataset.coverRetried = '0';
    delete img.dataset.coverBound;
    img.removeAttribute('src');
  }
  if (window.renderQueueSide) renderQueueSide();
  // renderQueueSide가 표지를 붙였어도 실패 상태면 한 번 더 강제 재시도
  if ((!img.getAttribute('src') || img.naturalWidth === 0) && window.bindCover) {
    delete img.dataset.coverBound;
    window.bindCover(img, t.path);
  }
  // 선택 곡 상세 사진도 같은 곡이면 같이 맞춘다
  const td = el('td-cover');
  const tdTitle = el('td-title');
  if (td && tdTitle && t.title && tdTitle.textContent === t.title &&
      (!td.getAttribute('src') || td.naturalWidth === 0) && window.bindCover) {
    delete td.dataset.coverBound;
    window.bindCover(td, t.path);
  }
}
window.__bpEnsureRightCover = ensureRightCover;
// 시작 직후: 상태 복원·스캔이 끝나는 시점마다 다시 확인
[300, 800, 1500, 3000, 6000, 10000].forEach(ms => setTimeout(ensureRightCover, ms));
setInterval(ensureRightCover, 2500);
const audioEl = el('audio');
if (audioEl) {
  audioEl.addEventListener('play', () => setTimeout(ensureRightCover, 60));
  audioEl.addEventListener('loadeddata', () => setTimeout(ensureRightCover, 60));
}
markTabs();
})();
