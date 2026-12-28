// Executed only in the top-level Tencent catalogue. Never inspect login frame
// contents, browser storage, cookies, network traffic or media locations.
(request) => {
  if (window.top !== window || location.origin !== 'https://y.qq.com') return null;
  const one = (s, root = document) => root.querySelector(s);
  const all = (s, root = document) => Array.from(root.querySelectorAll(s));
  const label = (node) => (node?.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 500);
  const shown = (el) => el && el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
  const first = (selector) => all(selector).find(shown);
  const click = (node) => {
    if (node && !node.matches('[disabled],[aria-disabled=true]')) {
      node.click();
      return true;
    }
    return false;
  };
  const id = (node, type) => {
    if (!node?.pathname || node.origin !== location.origin) return '';
    return node.pathname.match(new RegExp('/' + type + '/([a-zA-Z0-9]{1,64})(?:/|$)', 'i'))?.[1] || '';
  };
  const pick = (row, type) => one('a[href*="/' + type + '/"]', row);
  const unique = (rows) => [
    ...new Map(rows.filter((x) => x.mid && x.title).map((x) => [x.mid, x])).values(),
  ];
  const inProfile = /^\/n\/ryqq(?:_v2)?\/profile(?:\/|$)/.test(location.pathname);
  const modal = first('.login-box');
  // Header placeholders can remain visible while the profile is hydrated.
  // "退出登录" must never be treated as a sign-in control.
  const guest = all('.profile_unlogin__btn,.top_login__link:not([class*=avatar])').find(
    (element) =>
      shown(element) && /^(?:立即|点击)?登[录陆](?:QQ音乐)?$/.test(label(element).replace(/\s/g, '')),
  );
  const profileNav =
    inProfile &&
    all('.mod_tab__item,.mod_tab a,.profile_nav a,.profile_nav__item,[role=tab]').some(
      (element) => shown(element) && /我喜欢|创建的歌单|自建歌单|我创建/.test(label(element)),
    );
  const portrait = first(
    'img.profile__cover,.profile__cover img,.profile__cover_link img,img.top_login__cover,.top_login__cover img',
  );
  const name = (
    label(first('.profile__name')) ||
    label(first('.profile__tit,.top_login__name')) ||
    portrait?.alt?.trim() ||
    portrait?.title?.trim() ||
    ''
  ).slice(0, 80);
  const avatar = portrait?.getAttribute('data-src') || portrait?.getAttribute('src') || '';
  const user =
    !modal &&
    (profileNav ||
      (!guest &&
        !!first(
          '.top_login__cover,.top_login__avatar,.profile__name,.profile__tit,.mod_profile:not(.mod_profile_unlogin),.profile__cover',
        )));
  // Images and tracking pixels can still be pending after the app hydrates.
  const ready =
    document.readyState === 'complete' ||
    (document.readyState === 'interactive' &&
      (profileNav || !!modal || !!first('.songlist__item,.playlist__item')));
  // Look only at the signed-in account's badge, never an upsell or a song tag.
  const membership = () => {
    if (!user || !inProfile) return 'unknown';
    const badges = all(
      '.profile__tit [class*=vip],.profile__tit img,.profile__name [title],.profile__vip,.profile__icon,.top_login__vip,.top_login__user [class*=vip],.profile__tit [class*=lvzuan]',
    )
      .filter(shown)
      .map((node) =>
        [node.title, node.alt, node.getAttribute('aria-label'), label(node), node.className].join(' '),
      )
      .filter((s) => !/开通|续费|升级|购买|过期|未开通|disabled|inactive|gray|grey|_off/i.test(s))
      .join(' ');
    if (/超级会员|\bsvip\b|super_?vip|icon_svip/i.test(badges)) return 'super';
    if (/绿钻|豪华音乐会员|lvzuan|green_?vip|icon_lz\b/i.test(badges)) return 'green';
    return /普通用户|非会员/.test(badges) ? 'regular' : 'unknown';
  };
  const state = {
    membership: membership(),
    ready,
    signedIn: user,
    name: user ? name : '',
    avatar: user ? avatar : '',
    login: !!modal,
    guest: !!guest && !user,
    inProfile,
  };
  if (request.op === 'account') return state;
  if (request.op === 'login') {
    if (!inProfile || !ready || user) return state;
    if (modal) {
      // Keep Tencent's entire authorization and consent UI intact. Only the
      // site's surrounding navigation and unrelated client promotion are hidden.
      if (!one('#windnote-dialog')) {
        const style = document.createElement('style');
        style.id = 'windnote-dialog';
        style.textContent =
          'html,body{overflow:hidden!important;background:white!important;min-width:0!important} .login-box-download{display:none!important} .yqq-dialog-mask{background:white!important} .login-box{background:white!important}';
        document.head.append(style);
      }
      modal.style.translate = 'none';
      const box = modal.getBoundingClientRect();
      modal.style.translate =
        Math.round((innerWidth - box.width) / 2 - box.left) + 'px ' + Math.round(-box.top) + 'px';
      return { ...state, login: !!one('iframe', modal) };
    }
    if (guest && !guest.dataset.windnoteOpened && (globalThis.performance?.now() ?? Infinity) >= 1100) {
      guest.dataset.windnoteOpened = '1';
      click(guest);
    }
    return state;
  }
  const links = () =>
    all(
      '.mod_tab a,.mod_tab__item,.profile_nav a,.profile_nav__item,.part__tit a,.mod_tab a span,[role=tab]',
    ).filter(shown);
  const tabs = {
    favorites: /^(我喜欢|喜欢的歌曲|我喜欢的歌曲|喜欢)$/,
    created: /^(我创建的歌单|创建的歌单|自建歌单|我创建|自建|我创建的)$/,
    collected: /^(我收藏的歌单|收藏的歌单|我收藏|收藏歌单|收藏|我收藏的)$/,
    song: /^(单曲|歌曲)$/,
    playlist: /^歌单$/,
    album: /^专辑$/,
    singer: /^歌手$/,
  };
  const tab = (key) =>
    links().find((t) =>
      tabs[key]?.test(
        label(t)
          .replace(/[（(]?\s*\d+\s*[)）]?\s*$/, '')
          .trim(),
      ),
    );
  if (request.op === 'tab') {
    const link = tab(request.key);
    if (!link) return false;
    if (link.matches('[aria-selected=true],[class*=current],[class*=active]')) return true;
    return click(link.closest('a,[role=tab]') || link);
  }
  const currentPage =
    Number(
      label(
        first(
          '.mod_page_nav .current,.page_nav__item--current,.mod_page_nav strong,.mod_page_nav [aria-current=page]',
        ),
      ),
    ) || 1;
  const next =
    first(
      '.mod_page_nav .next,.mod_page_nav [title="下一页"],.page_nav__item--next,.js_pageindex_next,[aria-label="下一页"],.mod_page_nav .page_nav__next,.mod_page_nav .next_page',
    ) ||
    all('.mod_page_nav a,.mod_page_nav button').find(
      (link) => shown(link) && Number(label(link)) === currentPage + 1,
    );
  if (request.op === 'next') return click(next);
  if (request.op === 'jumpPage') {
    return click(
      all('.mod_page_nav a,.mod_page_nav button').find(
        (link) => shown(link) && Number(label(link)) === request.page,
      ),
    );
  }
  const duration = (row) => {
    const parts = label(one('.songlist__time,.songlist__other', row)).match(/\d{1,3}:\d{2}(?::\d{2})?/);
    return parts ? parts[0].split(':').reduce((t, n) => t * 60 + Number(n), 0) : 0;
  };
  const songs = () =>
    unique(
      all('.songlist__item,.song_list__item')
        .filter(shown)
        .map((row) => {
          const song = pick(row, 'songDetail');
          const album = pick(row, 'albumDetail');
          const artists = all('.songlist__artist a,.songlist__singer a', row).map(label).filter(Boolean);
          return {
            mid: id(song, 'songDetail'),
            title: label(song) || song?.title || '',
            artist: artists.join(' / ') || label(one('.songlist__artist,.songlist__singer', row)),
            album: label(one('.songlist__album', row)) || album?.title || '',
            albumMid: id(album, 'albumDetail'),
            duration: duration(row),
            vip: !!one('.songlist__icon_vip,.icon_vip,[title*=会员],.songlist__icon_pay', row),
          };
        }),
    );
  function artwork(row) {
    const image = one('.data__photo,.playlist__pic,.playlist__cover img,.singer_list__pic,img', row);
    const cover =
      image?.getAttribute('data-src') ||
      image?.getAttribute('data-original') ||
      image?.getAttribute('src') ||
      '';
    return {
      cover: cover.slice(0, 2048),
      description: label(
        one(
          '.playlist__desc,.playlist__intro,.data__desc_txt,.data__desc,.about__cont,.mod_about .about__more',
          row,
        ),
      ),
    };
  }
  function collections(kind) {
    const type = kind === 'album' ? 'albumDetail' : kind === 'singer' ? 'singer' : 'playlist';
    const scope = first('.mod_profile_main,.mod_search_result,.main') || document;
    const nodes = all('a[href*="/' + type + '/"]', scope)
      .filter(shown)
      .filter((link) => !link.closest('.songlist__item,.mod_header,.mod_footer,.mod_search_other'));
    return unique(
      nodes.map((link) => {
        const row =
          link.closest('.playlist__item,.playlist__item_box,.singer_list__item,li,.data') ||
          link.parentNode;
        const title =
          label(one('.playlist__title,.playlist__title_txt,.singer_list__title', row)) ||
          label(link) ||
          link.title ||
          one('img', link)?.alt ||
          '';
        return {
          mid: id(link, type),
          title: title.slice(0, 350),
          artist: label(one('.playlist__author,.playlist__author_list', row)),
          art: artwork(row),
        };
      }),
    );
  }
  const kind = request.kind;
  const collection = kind === 'playlist' || kind === 'singer' || kind === 'album';
  const items = collection ? collections(kind) : songs();
  const empty = !!first(
    '.mod_none,.mod_no_result,.mod_message,.none_txt,.none_txt__big,.mod_empty,.mod_no_data,.profile_cont__none,.search_result__none',
  );
  return {
    ...state,
    items: items.slice(0, 1000),
    empty,
    pageTitle: label(first('.data__name_txt,.data__name,.singer__name,.search_result__tit')),
    art:
      kind === 'song' && /\/playlist\//.test(location.pathname)
        ? artwork(first('.mod_data,.main') || document)
        : undefined,
    hasMore: !!next && !next.matches('[disabled],[aria-disabled=true],[class*=disabled]'),
    limited: !!first('.mod_client_guide,.client_guide__btn,.mod_more .mod_btn,.mod_client_guide__btn'),
    currentPage,
    available: ['favorites', 'created', 'collected', 'song', 'playlist', 'album', 'singer'].filter((k) =>
      tab(k),
    ),
  };
};
