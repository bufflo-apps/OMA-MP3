// OMA-MP3 v7 — 화면은 4단 하나만 쓴다 (레이아웃 선택 없음)
// 1단 왼쪽 트리(#side) / 2단 디렉토리·장르(#pro-col) / 3단 가운데 목록(#center) / 4단 오른쪽 Queue(#queue-panel)
// v11 이하에서 저장된 옛 레이아웃 값이 있어도 읽지 않고 4단으로 강제 마이그레이션한다.
// Docker판도 같은 4단 규칙을 쓴다 (themes/bufflo-mp3-layout.css + themes/THEMES.md).
(function () {
  'use strict';
  const el = id => document.getElementById(id);
  const LAYOUT = 'bufflo';

  // 디렉토리·장르 열(#pro-col)은 #app의 직접 자식이어야 그리드 2단이 된다.
  // 왼쪽 메뉴(#side) 안에 있으면 CSS만 4단으로 바꿔도 열이 생기지 않는다.
  function placeProCol() {
    const pro = el('pro-col'), app = el('app'), center = el('center');
    if (!pro || !app) return;
    if (pro.parentElement !== app) app.insertBefore(pro, center || null);
  }

  function applyLayout() {
    document.documentElement.dataset.layout = LAYOUT;
    placeProCol();
    try { localStorage.setItem('omamp3-layout', LAYOUT); } catch (e) {}
    // 열 너비가 바뀌므로 ag-grid/앨범 그리드 크기를 다시 맞춘다.
    requestAnimationFrame(() => {
      window.dispatchEvent(new Event('resize'));
      if (window.refreshGridSizes) window.refreshGridSizes();
      if (window.renderAlbumGrid) window.renderAlbumGrid();
      setTimeout(() => { if (window.refreshGridSizes) window.refreshGridSizes(); }, 90);
    });
    return LAYOUT;
  }
  window.__bpApplyLayout = applyLayout;
  applyLayout();

})();
