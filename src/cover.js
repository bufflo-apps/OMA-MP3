// 표지: 로컬 파일은 cover:// 주소. 실패하면 깨진 아이콘 대신 ♪ 자리표시가 보인다.
(() => {
  let ok = 0, fail = 0, timer = null;
  const report = () => { clearTimeout(timer); timer = setTimeout(() => {
    if (window.BPLog) BPLog.info('앨범표지 로드: 성공 ' + ok + '개, 실패 ' + fail + '개'); }, 1500); };
  window.coverUrl = path => 'cover://localhost/?path=' + encodeURIComponent(path);
  window.bindCover = (img, path) => {
    if (!img || !path) return;
    const url = window.coverUrl(path);
    if (img.dataset.coverBound === url && img.getAttribute('src')) return;
    if (img.dataset.coverUrl !== url) { img.dataset.coverUrl = url; img.dataset.coverRetried = '0'; }
    img.dataset.coverBound = url;
    img.onload = () => { ok++; img.classList.add('cover-ok'); img.style.display=''; const p = img.parentElement; if (p) p.classList.add('has-cover'); report(); };
    img.onerror = () => { fail++; img.removeAttribute('src'); img.classList.remove('cover-ok');
      const p0 = img.parentElement; if (p0) p0.classList.remove('has-cover');
      delete img.dataset.coverBound; report();
      // 시작 직후에는 표지 프로토콜이 아직 준비 안 돼 처음엔 실패할 수 있어 몇 번 다시 시도한다.
      const tries = +(img.dataset.coverRetried || 0);
      if (tries < 5) {
        img.dataset.coverRetried = String(tries + 1);
        setTimeout(() => { window.bindCover(img, path); }, 3000 * (tries + 1));
      } };
    img.src = url;
  };
})();
