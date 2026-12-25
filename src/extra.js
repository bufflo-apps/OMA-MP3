// OMA-MP3 v7 — 테마 + 로컬 검색 (서버 기능 없음)
// app.js 뒤에 로드, app.js 전역(state/save/render) 사용
(() => {
'use strict';
const el = id => document.getElementById(id);
const val = id => String(el(id) && el(id).value != null ? el(id).value : '').trim();

// ---------- 테마 ----------
let themeTouched = false;
// 공통 테마 8종 (색상 기반 이름): 차분한 카페 카라멜(기본)·연한그레이·슬레이트 블루 /
// 어두운 딥네이비 크림·검정·초록·다크그린·곤색·다크그레이.
// 아래 마이그레이션 표의 옛 키는 옛 저장값을 이어받기 위한 것뿐이다.
const BP_THEMES = ['caramel','light-gray','slate','deep-navy','onyx-green','dark-green','navy','dark-gray'];
const BP_THEME_MIGRATE = { psysonic:'deep-navy', spotify:'onyx-green', psy:'deep-navy',
  'black-green':'dark-green', 'dark-red':'dark-gray', sage:'light-gray' };
const BP_THEME_DEFAULT = 'caramel';
function normTheme(name) {
  const n = BP_THEME_MIGRATE[name] || name;
  return BP_THEMES.includes(n) ? n : BP_THEME_DEFAULT;
}
function storedTheme() {
  try {
    let saved = localStorage.getItem('omamp3-theme') || '';
    // 옛 통합본 localStorage에서 테마만 이어받는다 (새 키로 복사).
    if (!saved) {
      saved = localStorage.getItem('bufflosonic-theme') || '';
      if (saved) localStorage.setItem('omamp3-theme', saved);
    }
    return saved;
  } catch (e) { return ''; }
}
function applyTheme(name, persist) {
  const theme = normTheme(name);
  document.documentElement.dataset.theme = theme;
  for (const id of ['theme-select','theme-select-top']) {
    const sel = el(id);
    if (sel && sel.value !== theme) sel.value = theme;
  }
  if (persist !== false) {
    try { localStorage.setItem('omamp3-theme', theme); } catch (e) {}
  }
  return theme;
}
window.__bpApplyTheme = applyTheme;
function syncState(saveIt) {
  // 테마는 고른 값/저장된 값만 반영한다. 시작 직후 기본값으로 덮지 않는다.
  const lsTheme = storedTheme();
  state.theme = normTheme(themeTouched ? (val('theme-select-top') || val('theme-select')) : (lsTheme || state.theme || val('theme-select-top')));
  if (document.documentElement.dataset.theme !== state.theme) applyTheme(state.theme);
  if (saveIt) { try { const r = save(); if (r && r.catch) r.catch(() => {}); } catch (e) {} }
}
function restoreTheme() {
  if (themeTouched) return;
  const saved = storedTheme();
  if (saved) { state.theme = applyTheme(saved); return; }
  // 저장값이 아직 복원 전이면 기본 카라멜로만 보여주고 저장하지 않는다.
  // 그래야 상태 파일에 저장된 기존 테마를 기본값이 덮어쓰지 않는다.
  if (!window.__stateRestored) { applyTheme(BP_THEME_DEFAULT, false); return; }
  state.theme = applyTheme(state.theme || BP_THEME_DEFAULT);
}

// ---------- 로컬 검색 ----------
let searchTimer = null;
function applySearch(value) {
  const q = el('q');
  if (q && q.value !== value) q.value = value;
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { if (window.render) render(); }, 130);
}
window.__bpApplySearch = applySearch;
if (el('q')) el('q').addEventListener('input', () => applySearch(el('q').value));

// ---------- 초기화 ----------
for (const id of ['theme-select','theme-select-top']) {
  const sel = el(id);
  if (sel) sel.addEventListener('change', e => {
    themeTouched = true;
    state.theme = applyTheme(e.target.value);
    syncState(true);
  });
}
restoreTheme();
let restoreTries = 0;
const restoreTimer = setInterval(() => {
  restoreTheme();
  if (window.__stateRestored || ++restoreTries >= 16) clearInterval(restoreTimer);
}, 500);
})();
