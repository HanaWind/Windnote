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
  const visible = (el) =>
    el.getClientRects().length > 0 &&
    getComputedStyle(el).visibility !== 'hidden' &&
    !el.closest?.('[hidden],[aria-hidden=true]');
  const label = (el) => [el.textContent, el.label, el.title, el.getAttribute('aria-label')].join(' ').trim();
  const enabled = (el) =>
    !el.matches(
      ':disabled,[disabled],[aria-disabled=true],[class*=disabled],[class*=locked],[class*=unavailable],[class*=forbid]',
    ) &&
    !el.closest('[inert],[data-disabled=true],[data-locked=true],[aria-disabled=true],.disabled,.locked');
  const usable = (el, host = el) =>
    visible(host) &&
    belongsToSong(el, request.mid) &&
    enabled(el) &&
    !el.querySelector(
      'button:disabled,input:disabled,[aria-disabled=true],.lock,[class^=lock],[class*=_lock],[class*="-lock"],[title*=开通]',
    ) &&
    !/购买|开通|客户端|安装|升级|仅限|不可|付费|到期|试看|试听|剩余0/.test(label(el));
  const belongsToSong = (el, target) => {
    const selector = '[data-song-mid],[data-songmid],[data-mid]';
    for (const node of [el, el.parentElement?.closest(selector)]) {
      const data = node?.dataset;
      for (const id of [data?.songMid, data?.songmid, data?.mid]) {
        if (id != null && (!target || id !== target)) return false;
      }
    }
    return true;
  };
  // A native radio can be visually hidden behind its associated label.
  // Keep the input as the source of selection state. Only use its unique
  // visible label when it belongs to this song and this particular picker.
  const labels = new Map();
  const hostFor = (el, menu) => {
    if (el.tagName !== 'INPUT' || el.type !== 'radio' || !el.labels?.length) return el;
    const linked = Array.from(el.labels).filter(visible);
    const [host] = linked;
    if (
      linked.length !== 1 ||
      host.control !== el ||
      (menu && !menu.contains(host)) ||
      !belongsToSong(host, request.mid) ||
      !usable(host) ||
      el.closest?.('[hidden],[aria-hidden=true]') ||
      host.querySelector?.('button,a[href],[role=button]')
    )
      return null;
    labels.set(el, host);
    return host;
  };
  const level = (el) => {
    if (!el) return null;
    const host = labels.get(el);
    const t = host ? label(el) + ' ' + label(host) : label(el);
    if (/臻品|母带|Hi[- ]?Res|全景声|沉浸|杜比/i.test(t)) return null;
    // A wrapper may contain several options. Require a single consistent grade
    // across visible labels and explicit public control attributes.
    const grades = new Set();
    if (/无损|\bSQ\b|\bFLAC\b/i.test(t)) grades.add('sq');
    if (/高品(?:质)?(?=$|\s|[（(])|高音质|高质(?=$|\s|[（(])|\bHQ\b|\b320\s*k(?:bps|bit\/s|b\/s)?\b/i.test(t))
      grades.add('hq');
    if (/标准|普通|\b128\s*k(?:bps|bit\/s|b\/s)?\b/i.test(t)) grades.add('standard');
    const data = el.dataset || {};
    for (const value of [
      data.downloadQuality,
      data.quality,
      data.bitrate,
      data.bitRate,
      host?.dataset?.quality,
      host?.dataset?.bitrate,
      host?.dataset?.bitRate,
      host?.dataset?.downloadQuality,
      (el.tagName === 'OPTION' || (el.tagName === 'INPUT' && el.type === 'radio')) &&
      /^(?:standard|hq|sq|lossless|flac|128|320|128000|320000)$/i.test(el.value)
        ? el.value
        : undefined,
    ]) {
      if (value == null || value === '') continue;
      const token = String(value).trim().toLowerCase();
      if (/^(?:sq|flac|lossless)$/.test(token)) grades.add('sq');
      else if (/^(?:hq|320(?:\s*k(?:bps|bit\/s|b\/s)?)?|320000(?:\s*bps)?)$/.test(token)) grades.add('hq');
      else if (/^(?:standard|128(?:\s*k(?:bps|bit\/s|b\/s)?)?|128000(?:\s*bps)?)$/.test(token))
        grades.add('standard');
      else return null;
    }
    return grades.size === 1 ? [...grades][0] : null;
  };
  const ready = document.readyState !== 'loading';
  const login = all('.login-box').some(visible);
  const result = { ready, login, options: [], opened: false, submitted: false };
  if (!ready || login) return result;
  const actions = all(
    '.data__actions button,.data__actions a,.js_download,.mod_btn_download,[data-action="download"]',
  );
  const menu = actions.find((el) => usable(el) && /^(下载|下载歌曲|选择下载音质)(?:\s|$)/.test(label(el)));
  const native = new Map();
  const choicesForSong = () => {
    const id = menu?.getAttribute('aria-controls') || menu?.getAttribute('aria-owns');
    const popup = id && document.getElementById(id);
    if (id && (!popup || !belongsToSong(popup, request.mid))) return [];
    const selector =
      '.download_quality__item,.mod_download .quality_list__item,.mod_download [data-quality],.mod_download [data-bitrate],.download_quality [role=option],.download_list__item,[data-download-quality],a[download][data-quality],a[download][data-bitrate],.mod_download [role=menuitem],.download_quality button,.download_quality [role=radio],.mod_download [role=radio],.mod_download input[type=radio],.download_quality input[type=radio],.download_quality [role=menuitemradio],.download_quality [data-bitrate],.download_quality [data-quality]';
    const entries = popup
      ? popup.querySelectorAll(
          selector +
            ',[role=option],[role=menuitem],[role=menuitemradio],[role=radio],input[type=radio],button,[data-quality],[data-bitrate]',
        )
      : all(selector);
    const items = Array.from(entries).filter((el) => {
      if (el.matches('select,option,label') || el.querySelector?.('input[type=radio]')) return false;
      const host = hostFor(el, popup);
      return host && usable(el, host) && level(el);
    });
    if (items.length) return items;
    // Native options have no layout box. Only trust one visible download
    // picker, with its own enabled state and the current song's identity.
    const pickers = popup
      ? popup.matches?.('select')
        ? [popup]
        : popup.querySelectorAll('select')
      : all(
          '.mod_download select,.download_quality select,select[data-action="download-quality"],select[aria-label="下载音质"]',
        );
    const available = Array.from(pickers).filter(
      (el) => el.options && !el.multiple && visible(el) && enabled(el) && belongsToSong(el, request.mid),
    );
    if (available.length !== 1) return [];
    const [picker] = available;
    for (const option of picker.options) {
      if (option.hidden || option.closest('[hidden],optgroup:disabled,[aria-hidden=true]')) continue;
      if (usable(option, picker) && level(option)) native.set(option, picker);
    }
    return [...native.keys()];
  };
  let choices = choicesForSong();
  if (request.op === 'open' && !choices.length && menu) {
    if (menu.getAttribute('aria-expanded') !== 'true') menu.click();
    result.opened = true;
    choices = choicesForSong();
  }
  result.options = [...new Set(choices.map(level))];
  if (!menu && !choices.length && document.readyState === 'complete') {
    result.clientOnly = actions.some(
      (el) => visible(el) && /仅限客户端|请在客户端|下载客户端|安装客户端/.test(label(el)),
    );
  }
  if (request.op === 'save' || request.op === 'confirm') {
    const item = choices.find((el) => level(el) === request.quality);
    if (item) {
      // In a two-step dialog, a quality radio only selects a grade. Do not
      // guess the action from an unrelated button or submit a purchase.
      const radio = item.matches('[role=radio],input[type=radio],[role=menuitemradio]');
      const picker = native.get(item);
      if (request.op === 'save') {
        if (picker) {
          picker.selectedIndex = item.index;
          picker.dispatchEvent(new Event('input', { bubbles: true }));
          picker.dispatchEvent(new Event('change', { bubbles: true }));
        } else (labels.get(item) || item).click();
        result.submitted = true;
        result.needsConfirmation = !!picker || radio;
      } else if (
        picker ? picker.selectedIndex === item.index : radio && item.matches(':checked,[aria-checked=true]')
      ) {
        const box = (picker || item).closest('.mod_download,.download_quality,[role=dialog]');
        const buttons =
          box && belongsToSong(box, request.mid)
            ? Array.from(box.querySelectorAll('button,[role=button]')).filter(
                (el) =>
                  el !== item &&
                  usable(el) &&
                  /^(确认下载|立即下载|开始下载)$/.test(el.textContent.trim()) &&
                  !/支付|扣费|积分|消耗|订单|试用|订阅|充值|续费|兑换/.test(label(el)),
              )
            : [];
        if (
          buttons.length === 1 &&
          !/支付|付费|扣费|购买|订单|开通|消耗|订阅|兑换|[¥￥]/.test(box.textContent)
        ) {
          buttons[0].click();
          result.submitted = true;
        }
      }
    }
  }
  return result;
};
