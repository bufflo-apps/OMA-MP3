// OMA-MP3 v7 — 설정 팝업 (로컬 전용: 음악 폴더·테마·통계·로그)
(() => {
'use strict';
const el = id => document.getElementById(id);
const lsSet = (k, v) => { try { localStorage.setItem(k, v); } catch (e) {} };

function fillPopup() {
  // 로컬 폴더 칸은 저장된 폴더를 보여준다 (빈 칸/기본값으로 덮지 않음)
  const savedLocal = (state.folder || '').trim();
  if (savedLocal) el('folder').value = savedLocal;
}
async function savePopup() {
  const localFolder = el('folder').value.trim();
  if (localFolder) {
    state.folder = localFolder;
    window.__bpFolderChosen = true;
    lsSet('omamp3-local-folder', localFolder);
  }
  try { if (window.__bpSaveNow) await window.__bpSaveNow(); else if (window.save) await save(true); }
  catch (e) { el('settings-status').textContent = '저장 실패: ' + e; return; }
  el('settings-status').textContent = '저장했어요.' + (localFolder ? ' 로컬 폴더: ' + localFolder : '');
}
function openPopup() {
  fillPopup();
  if (window.__bpFillStats) window.__bpFillStats();
  el('settings-box').hidden = false;
}
window.openSettingsPopup = openPopup;
el('settings-btn').onclick = () => openPopup();
el('settings-close').onclick = async () => { await savePopup(); el('settings-box').hidden = true; };
el('settings-save').onclick = savePopup;
el('settings-box').addEventListener('click', e => {
  if (e.target === el('settings-box')) { savePopup().then(() => { el('settings-box').hidden = true; }); }
});
})();
