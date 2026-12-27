// Project only explicitly enabled, per-quality *web download* controls.
// A client install link, an audio player or a VIP badge never grants a download.
(request) => {
  if (
    window.top !== window ||
    location.origin !== 'https://y.qq.com' ||
    !/^\/n\/ryqq(?:_v2)?\/songDetail\/[a-zA-Z0-9]+\/?$/.test(location.pathname) ||
    location.pathname.split('/').filter(Boolean).at(-1) !== request.mid
  )
    return null;
  const all = (s) => Array.from(document.querySelectorAll(s));
  const visible = (el) => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
  const label = (el) => [el.textContent, el.title, el.getAttribute('aria-label')].join(' ').trim();
  const usable = (el) =>
    visible(el) &&
    !el.matches('[disabled],[aria-disabled=true],[class*=disabled],[class*=locked],[class*=forbid]') &&
    !el.closest('[aria-disabled=true],.disabled,.locked') &&
    !el.querySelector('[class*=lock],[title*=开通]') &&
    !/购买|开通|客户端|安装|升级|仅限|不可|付费|到期|试看|试听|剩余0/.test(label(el));
  const level = (el) => {
    const text = label(el);
    if (/臻品|杜比|Hi[- ]?Res|母带/i.test(text)) return;
    if (/无损|\bSQ\b|FLAC/i.test(text)) return 'sq';
    if (/高品质|高音质|\bHQ\b|320\s*k/i.test(text)) return 'hq';
    if (/标准|普通|128\s*k/i.test(text)) return 'standard';
  };
  const ready = document.readyState === 'complete';
  const login = all('.login-box').some(visible);
  const actions = all('.data__actions button,.data__actions a,.js_download,.mod_btn_download');
  const menu = actions.find((el) => usable(el) && /^(下载|下载歌曲|选择下载音质)(?:\s|$)/.test(label(el)));
  const choices = all(
    '.download_quality__item,.mod_download .quality_list__item,.mod_download [data-quality],.download_quality [role=option],.download_list__item,[data-download-quality],a[download][data-quality]',
  ).filter((el) => usable(el) && level(el));
  const result = { ready, login, options: [], opened: false, submitted: false };
  if (!ready || login) return result;
  result.options = [...new Set(choices.map(level))];
  if (request.op === 'open' && !choices.length && menu) {
    menu.click();
    result.opened = true;
  }
  if (request.op === 'save') {
    const item = choices.find((el) => level(el) === request.quality);
    if (item) {
      item.click();
      result.submitted = true;
    }
  }
  return result;
};
