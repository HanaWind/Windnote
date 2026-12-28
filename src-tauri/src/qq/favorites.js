// Run only on the signed-in user's own QQ Music profile. The browser attaches
// its normal session to a fixed, read-only catalogue request. User identifiers
// used for paging stay here. Only selected display metadata leaves this view.
(request) => {
  if (
    window.top !== window ||
    location.origin !== 'https://y.qq.com' ||
    !/^\/n\/ryqq(?:_v2)?\/profile(?:\/|$)/.test(location.pathname)
  )
    return null;
  const slot = Symbol.for('windnote.profile.library');
  const previous = window[slot];
  const waiting = { phase: 'waiting' };
  if (request.op === 'poll') {
    if (!previous) return { phase: 'unavailable' };
    const packet = previous.packet;
    if (!packet) return waiting;
    previous.packet = null;
    if (!packet.more && !previous.details && !previous.saved && !previous.created) delete window[slot];
    return packet;
  }
  if (request.op === 'details') {
    if (!previous?.details || previous.running) return { phase: 'unavailable' };
    previous.details.then((result) => (previous.packet = result));
    previous.details = null;
    return waiting;
  }
  if (request.op === 'saved' || request.op === 'created') {
    if (!previous?.[request.op] || previous.running) return { phase: 'unavailable' };
    previous[request.op]();
    return waiting;
  }
  if (request.op === 'next') {
    if (!previous?.next || previous.running) return { phase: 'unavailable' };
    previous.next();
    return waiting;
  }
  if (request.op !== 'favorites') return null;
  const job = { running: false };
  window[slot] = job;
  const limit = 100;
  const valid = (value) => /^[a-zA-Z0-9]{1,64}$/.test(String(value || ''));
  const numeric = (value) =>
    /^[1-9][0-9]{0,17}$/.test(String(value || '')) && Number.isSafeInteger(Number(value));
  const text = (value) =>
    typeof value === 'string'
      ? value
          .trim()
          .replaceAll('&quot;', '"')
          .replaceAll('&#39;', "'")
          .replaceAll('&lt;', '<')
          .replaceAll('&gt;', '>')
          .replaceAll('&amp;', '&')
          .slice(0, 500)
      : '';
  const read = async (module, method, param, timeout = 8000) => {
    const payload = { comm: { format: 'json', ct: 24, cv: 0 }, library: { module, method, param } };
    const response = await fetch(
      'https://u.y.qq.com/cgi-bin/musicu.fcg?data=' + encodeURIComponent(JSON.stringify(payload)),
      {
        credentials: 'include',
        redirect: 'error',
        cache: 'no-store',
        signal: AbortSignal.timeout(timeout),
      },
    );
    if (!response.ok || Number(response.headers.get('content-length')) > 4000000) throw Error();
    const json = await response.json();
    const result = json?.library;
    if (json?.code !== 0 || result?.code !== 0 || !result.data || Number(result.data.code || 0) !== 0)
      return null;
    return result.data;
  };
  // The self-scoped membership response is evaluated in the signed-in
  // provider view. Return only the current tier, never other account data.
  const product = async () => {
    const data = await read('VipLogin.VipLoginInter', 'vip_login_base', {}, 3000);
    if (!data?.identity) return 'unknown';
    const flag = (v) => v === true || v === 1 || v === '1';
    const off = (v) => v === false || v === 0 || v === '0';
    const identity = data.identity;
    const svip = data.svip ?? identity.svip;
    if (flag(svip)) return 'super';
    if (flag(identity.vip) || flag(identity.HugeVip)) return 'green';
    if (off(svip) && off(identity.vip)) return 'regular';
    return 'unknown';
  };
  const productInfo = request.profile ? product().catch(() => 'unknown') : null;
  const listId = (item) =>
    [item?.tid, item?.disstid, item?.dissid, item?.id].find((value) =>
      typeof value === 'string' ? /^[1-9]\d{0,18}$/.test(value) : numeric(value),
    );
  const likesIds = new Set();
  // Project only display metadata. A playlist id (tid) is not its owner's
  // directory index (dirId). Directory 201 is already the Likes section.
  const summaries = (items, saved, deleted) => {
    const removed = new Set(Array.isArray(deleted) ? deleted.map(String) : []);
    const output = [];
    for (const p of items) {
      if (!p || Number(p.invalid) === 1) continue;
      const mid = String(listId(p) ?? '');
      if (!mid || removed.has(mid)) continue;
      const directory = Number(p.dirId ?? p.dirid ?? p.dir_id);
      if (!saved && directory === 201) {
        likesIds.add(mid);
        continue;
      }
      const title =
        text(p.dirName) ||
        text(p.dirname) ||
        text(p.title) ||
        text(p.name) ||
        text(p.dissname) ||
        text(p.diss_name);
      const cover =
        text(p.picUrl) ||
        text(p.picurl) ||
        text(p.bigpicUrl) ||
        text(p.logo) ||
        text(p.cover) ||
        text(p.cover_url) ||
        text(p.diss_cover) ||
        text(p.albumPicUrl);
      const description = (text(p.desc) || text(p.description) || text(p.introduction)).replace(
        /<br\s*\/?>/gi,
        ' ',
      );
      if (title || cover || description)
        output.push({
          mid,
          cover,
          description,
          ...(title ? { title } : {}),
          ...(saved ? { saved } : {}),
          ...(!saved && directory > 0 ? { directory: true } : {}),
        });
    }
    return output;
  };
  // GetPlaylistByUin returns all created playlists without a range.
  const lists = async (owner) => {
    if (!owner) return null;
    const page = await read(
      'music.musicasset.PlaylistBaseRead',
      'GetPlaylistByUin',
      { uin: String(owner) },
      3000,
    );
    if (!Array.isArray(page?.v_playlist)) return null;
    return page;
  };
  // Both profile sources are scoped to the same provider-owned page.
  // The legacy directory also accepts the opaque public profile identifier,
  // which can be the only identifier present when numeric lookup is unavailable.
  const directoryPage = async (owner, offset, size) => {
    const url =
      'https://c.y.qq.com/rsc/fcgi-bin/fcg_user_created_diss?format=json&hostuin=' +
      encodeURIComponent(owner) +
      '&sin=' +
      offset +
      '&size=' +
      size;
    const response = await fetch(url, {
      credentials: 'include',
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(4000),
    });
    if (!response.ok || Number(response.headers.get('content-length')) > 4000000) throw Error();
    const json = await response.json();
    if (json?.code !== 0 || !json.data) throw Error();
    return json.data;
  };
  function preparePages(kind, owner) {
    if (!owner) return;
    const saved = kind === 'saved';
    let offset = 0;
    const size = 100;
    const seen = new Set();
    async function loadPage() {
      const reply = saved
        ? await read(
            'music.musicasset.PlaylistFavRead',
            'CgiGetPlaylistFavInfo',
            { uin: owner, offset, size },
            4000,
          )
        : await directoryPage(owner, offset, size);
      const rows = saved ? reply?.v_list : (reply?.disslist ?? reply?.list);
      if (!Array.isArray(rows) || Number(reply.hide) === 1) throw Error();
      const artwork = summaries(rows, saved, reply.v_delTids).filter((item) => {
        if (seen.has(item.mid)) return false;
        seen.add(item.mid);
        return true;
      });
      offset += rows.length;
      const total = reply.total ?? reply.totoal;
      const wanted =
        Number(reply.hasmore) === 1 ||
        offset < Number(total) ||
        (total == null && reply.hasmore == null && rows.length >= size);
      const more =
        wanted && !!rows.length && (!!artwork.length || offset === rows.length) && offset < 10000;
      return {
        phase: kind,
        artwork,
        likesIds: [...likesIds],
        more,
        limited: (wanted && !more) || !!reply.v_failTids?.length,
      };
    }
    // Start the first page while favourites and the rendered lists are being
    // read. Later pages are requested individually to limit WebView memory.
    const fetchPage = () => loadPage().catch(() => ({ phase: 'unavailable' }));
    let initial = fetchPage();
    job[kind] = () => {
      job.running = true;
      (initial ?? fetchPage()).then((packet) => {
        initial = null;
        if (!packet.more) job[kind] = null;
        job.packet = packet;
        job.running = false;
      });
    };
  }
  const playlist = (identity, offset, count = limit) =>
    read('music.srfDissInfo.DissInfo', 'CgiGetDiss', {
      disstid: 0,
      ...identity,
      song_begin: offset,
      song_num: count,
      userinfo: true,
      orderlist: true,
      tag: true,
    });
  const liked = (data) =>
    Number(data?.dirinfo?.dirid ?? data?.dirinfo?.dirId) === 201 && Array.isArray(data?.songlist);
  const mine = (data) => {
    const info = data?.dirinfo;
    if (!info) return false;
    return (
      Number(info.owndir) === 1 ||
      (numeric(data.login_uin) && String(data.login_uin) === String(info.host_uin)) ||
      (!!data.encrypt_login && data.encrypt_login === info.encrypt_uin)
    );
  };
  const identity = { dirid: 201 };
  let name = '',
    avatar = '',
    membership = 'unknown',
    offset = 0,
    first;
  // The default directory is scoped to this session. On some versions the
  // service also expects the public owner ID supplied with one's own lists.
  const identify = async () => {
    first = await playlist(identity, 0);
    if (liked(first) && (first.songlist.length || mine(first))) return;
    let owner = first;
    if (numeric(request.created))
      owner = (await playlist({ disstid: Number(request.created) }, 0, 1)) || owner;
    const info = owner?.dirinfo;
    const nick = text(info?.host_nick) || text(info?.creator?.nick);
    const owned = mine(owner) || (!!nick && nick === request.name);
    const publicId = owner?.encrypt_login || (owned && info?.encrypt_uin);
    const member = Number(owner?.login_uin) || (owned && Number(info?.host_uin));
    if (owned) {
      name = nick;
      avatar = text(info?.headurl) || text(info?.creator?.headurl);
    }
    if (typeof publicId === 'string' && publicId.length > 6 && publicId.length <= 160) {
      identity.enc_host_uin = publicId;
    } else if (numeric(member)) identity.host_uin = member;
    else return;
    first = await playlist(identity, 0);
    if (liked(first) && first.songlist.length) return;
    if (!numeric(member)) return;
    const lists = await read('music.musicasset.PlaylistBaseRead', 'GetPlaylistByUin', {
      uin: String(member),
    });
    const own = lists?.v_playlist?.find(
      (list) => Number(list.dirId ?? list.dirid) === 201 && numeric(list.tid),
    );
    if (own) {
      identity.disstid = Number(own.tid);
      first = await playlist(identity, 0);
    }
  };
  const project = (s) => {
    const album = s.album || {};
    return {
      mid: String(s.mid),
      title: text(s.title) || text(s.name),
      artist: Array.isArray(s.singer)
        ? s.singer
            .map((a) => text(a.name))
            .filter(Boolean)
            .join(' / ')
            .slice(0, 500)
        : '',
      album: text(album.name) || text(album.title),
      albumMid: valid(album.mid) ? String(album.mid) : '',
      duration: Math.max(0, Math.min(604800, Number(s.interval) || 0)),
      vip: Number(s.pay?.pay_play ?? s.pay?.payplay) === 1,
      vipDownload: Number(s.pay?.pay_down ?? s.pay?.paydownload) === 1,
    };
  };
  const page = async () => {
    if (offset === 0) await identify();
    const data = offset === 0 ? first : await playlist(identity, offset);
    first = undefined;
    if (!liked(data)) return { phase: 'unavailable', name, avatar };
    const directory = data.dirinfo;
    const raw = data.songlist;
    if (offset === 0) {
      // Never substitute a different playlist for the current account's
      // favourites. Use the rendered preview for a cross-check when available.
      const overlap = raw.some((s) => request.preview.includes(s.mid));
      if (
        !mine(data) &&
        !overlap &&
        (request.preview.length || (!identity.enc_host_uin && !identity.host_uin))
      )
        return { phase: 'unavailable', name, avatar };
      name = text(directory.host_nick) || text(directory.creator?.nick) || name;
      avatar = text(directory.headurl) || text(directory.creator?.headurl) || avatar;
      // Only explicit product flags for the authenticated owner are evidence.
      // A generic "vip" number can describe unrelated products.
      const self = data.login_user_info || (mine(data) && (directory.creator || directory));
      if (self) {
        const svip = self.is_svip ?? self.isSuperVip ?? self.is_super_vip;
        const green = self.is_green_vip ?? self.isGreenVip ?? self.is_lvzuan ?? self.is_luxury_vip;
        if (Number(svip) === 1) membership = 'super';
        else if (Number(green) === 1) membership = 'green';
        else if (svip != null && green != null && Number(svip) === 0 && Number(green) === 0)
          membership = 'regular';
      }
      // The account badge and playlist artwork must not delay playable rows.
      if (request.profile) {
        const favoriteId = listId(directory);
        if (favoriteId && String(favoriteId) !== '201') likesIds.add(String(favoriteId));
        const own = mine(data);
        const owner = [
          data.login_uin,
          data.login_user_info?.uin,
          own && directory.host_uin,
          own && directory.creator?.uin,
          identity.host_uin,
        ].find(numeric);
        const publicId = [
          data.encrypt_login,
          data.login_user_info?.encrypt_uin,
          own && directory.encrypt_uin,
          own && directory.creator?.encrypt_uin,
          identity.enc_host_uin,
        ].find((s) => typeof s === 'string' && s.length > 0 && s.length <= 160 && s !== '0');
        preparePages('saved', publicId);
        const created = lists(owner)
          .catch(() => null)
          .then((page) => {
            const artwork = page ? summaries(page.v_playlist, false, page.v_delTid) : [];
            // Do not send offsets to GetPlaylistByUin. If the provider cannot
            // confirm completion, supplement it with the paged profile directory.
            if (
              !page ||
              !page.v_playlist.length ||
              Number(page.bFinish) !== 1 ||
              Number(page.total) > page.v_playlist.length
            )
              preparePages('created', publicId || owner);
            return artwork;
          });
        job.details = Promise.all([productInfo, created]).then(([tier, artwork]) => ({
          phase: 'details',
          membership: tier,
          likesIds: [...likesIds],
          artwork,
        }));
      }
    }
    offset += raw.length;
    const total = Math.max(
      0,
      Math.min(1000000, Math.max(Number(data.total_song_num) || 0, Number(directory.songnum) || 0)),
    );
    const more =
      !!raw.length && (offset < total || Number(data.hasmore) === 1 || (!total && raw.length === limit));
    const items = raw
      .filter((s) => valid(s.mid))
      .map(project)
      .filter((s) => s.title);
    return {
      phase: 'ok',
      membership,
      name,
      avatar,
      items,
      total,
      more,
      limited: items.length < raw.length || Number(data.filter_song_num) > 0,
    };
  };
  job.next = () => {
    job.running = true;
    page()
      .then(
        (packet) => (job.packet = packet),
        () => (job.packet = { phase: 'unavailable', name, avatar }),
      )
      .finally(() => (job.running = false));
  };
  job.next();
  return waiting;
};
