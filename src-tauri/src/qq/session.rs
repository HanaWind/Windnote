use super::{Artwork, Kind, Membership, Page, Service, Song};
use crate::{
    library::{Database, Result},
    player::{Action, Player},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, State, Url, Webview, WebviewUrl,
    webview::{NewWindowResponse, PermissionResponse, WebviewBuilder},
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};

const LOGIN: &str = "qq-login";
const CATALOG: &str = "qq-catalog";
const PANEL: &str = include_str!("panel.js");
const SIGNED: &str = "qqResume";

// Opt-in UI diagnostics. Only fixed flag names and booleans can reach
// stderr. No identity, page text, query, URL, song or playlist is logged.
fn checking_connection() -> bool {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::args_os().any(|a| a == "--connection-check"))
}

fn report_ui(operation: &Value, raw: &str) {
    if !checking_connection() {
        return;
    }
    let op = match operation["op"].as_str() {
        Some(
            op @ ("login" | "account" | "tab" | "read" | "start" | "landing" | "poll" | "inspect"
            | "hoverQuality" | "selectQuality"),
        ) => op,
        _ => return,
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return;
    };
    if op == "tab" {
        eprintln!("profile tab available={}", value.as_bool().unwrap_or(false));
        return;
    }
    let flag = |key: &str| value[key].as_bool().unwrap_or(false);
    if matches!(op, "inspect" | "hoverQuality" | "selectQuality") {
        eprintln!(
            "transport {op} control={} listed={} options={} reported={} selected={}",
            flag("canInspect"),
            flag("listed"),
            value["options"].as_array().is_some_and(|v| !v.is_empty()),
            value["actual"].is_string(),
            flag("selected")
        );
        return;
    }
    let rows = value["items"]
        .as_array()
        .is_some_and(|items| !items.is_empty());
    let tabs = value["available"]
        .as_array()
        .is_some_and(|items| !items.is_empty());
    if op == "poll" && value["phase"] == "waiting" {
        return;
    }
    let name = value["name"].as_str().is_some_and(|s| !s.is_empty());
    let avatar = value["avatar"]
        .as_str()
        .and_then(super::favorites::avatar)
        .is_some();
    let extended = value["items"]
        .as_array()
        .is_some_and(|items| items.len() > 10);
    let accepted = value["phase"] == "ok";
    eprintln!(
        "{op} ready={} profile={} guest={} dialog={} member={} tabs={tabs} rows={rows} more={} limited={} started={} blocked={} name={name} avatar={avatar} extended={extended} accepted={accepted}",
        flag("ready"),
        flag("inProfile"),
        flag("guest"),
        flag("login"),
        flag("signedIn"),
        flag("hasMore") || flag("more"),
        flag("limited"),
        flag("started"),
        flag("failed")
    );
}

#[derive(Default, Deserialize, Serialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    membership: Membership,
    ready: bool,
    pub signed_in: bool,
    pub name: String,
    avatar: String,
    login: bool,
    guest: bool,
    in_profile: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Content {
    art: Option<Artwork>,
    #[serde(flatten)]
    account: Account,
    items: Vec<Song>,
    empty: bool,
    available: Vec<String>,
    page_title: String,
    current_page: u16,
    has_more: bool,
    limited: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CloudLibrary {
    likes_ids: Vec<String>,
    membership: Membership,
    name: String,
    avatar: String,
    favorites: Vec<Song>,
    favorites_total: usize,
    favorites_limited: bool,
    playlists: Vec<Song>,
    collected: Vec<Song>,
    limited: bool,
}

pub(super) fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("y.qq.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.path().starts_with("/n/ryqq_v2/")
            || url.path().starts_with("/n/ryqq/")
            || url.path().starts_with("/portal/"))
}
pub(super) fn url(route: &str) -> Result<Url> {
    let url =
        Url::parse(&format!("https://y.qq.com/n/ryqq_v2/{route}")).map_err(|_| "invalidQuery")?;
    if !allowed(&url) {
        return Err("invalidQuery".into());
    }
    Ok(url)
}

pub(super) fn profile_dir(app: &AppHandle) -> Result<PathBuf> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "qqUnavailable")?
        .join("TencentWeb");
    std::fs::create_dir_all(&path).map_err(|_| "qqUnavailable")?;
    Ok(path)
}

// This is a one-way evaluation of a small fixed operation. The remote view
// receives no application commands. Deserialization discards unrequested fields.
pub(super) async fn evaluate<T: DeserializeOwned>(
    view: &Webview,
    script: &str,
    request: Value,
) -> Result<T> {
    if !allowed(&view.url().map_err(|_| "qqUnavailable")?) {
        return Err("qqUnavailable".into());
    }
    // Reuse the compiled adapter within the current document. A navigation
    // drops the entry automatically. Never put credentials or IPC here.
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    script.hash(&mut hash);
    let key = format!("Symbol.for('windnote.adapter.{:x}')", hash.finish());
    let probe =
        format!("typeof window[{key}]==='function'?window[{key}]({request}):'windnote-install'");
    let mut raw = run_script(view, probe).await?;
    if raw == r#""windnote-install""# {
        let script = script.trim().trim_end_matches(';');
        raw = run_script(view, format!("(window[{key}]=({script}))({request})")).await?;
    }
    report_ui(&request, &raw);
    serde_json::from_str(&raw).map_err(|_| "qqFormat".into())
}

async fn run_script(view: &Webview, code: String) -> Result<String> {
    let (tx, mut rx) = mpsc::channel(1);
    view.eval_with_callback(code, move |data| {
        let _ = tx.try_send(data);
    })
    .map_err(|_| "qqUnavailable")?;
    let raw = timeout(Duration::from_secs(4), rx.recv())
        .await
        .map_err(|_| "qqNetwork")?
        .ok_or("qqUnavailable")?;
    if raw.len() > 4_000_000 {
        return Err("qqLimit".into());
    }
    Ok(raw)
}

// Hidden transport and catalogue views never display artwork. Leave the
// consent UI, media, documents and provider API requests completely alone.
pub(super) fn suppress_art(view: &Webview) {
    #[cfg(windows)]
    {
        use webview2_com::{
            Microsoft::Web::WebView2::Win32::{
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT as FONT,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE as IMAGE,
            },
            WebResourceRequestedEventHandler,
        };
        use windows::core::w;
        // SAFETY: register on the owning UI thread. The handler holds only
        // the environment, not the controller or webview, to avoid a cycle.
        let _ = view.with_webview(|wv| unsafe {
            let Ok(browser) = wv.controller().CoreWebView2() else {
                return;
            };
            let env = wv.environment();
            let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = Default::default();
                    args.ResourceContext(&mut kind)?;
                    if kind == IMAGE || kind == FONT {
                        let empty = env.CreateWebResourceResponse(
                            None,
                            204,
                            w!("No Content"),
                            w!("Cache-Control: no-store"),
                        )?;
                        args.SetResponse(&empty)?;
                    }
                }
                Ok(())
            }));
            let mut token = 0;
            if browser
                .add_WebResourceRequested(&handler, &mut token)
                .is_ok()
            {
                for kind in [IMAGE, FONT] {
                    let _ = browser.AddWebResourceRequestedFilter(w!("https://*"), kind);
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = view;
}

fn panel(app: &AppHandle, label: &'static str, target: Url) -> Result<Webview> {
    let win = app.get_window("main").ok_or("qqUnavailable")?;
    let builder = WebviewBuilder::new(label, WebviewUrl::External(target))
        .data_directory(profile_dir(app)?)
        .focused(false)
        .devtools(false)
        .disable_drag_drop_handler()
        .on_navigation(allowed)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny);
    let builder = if label == LOGIN {
        builder.initialization_script_for_all_frames(include_str!("qr-tab.js"))
    } else {
        builder
    };
    // A correctly sized, off-screen surface keeps the desktop site layout.
    let view = win
        .add_child(
            builder,
            LogicalPosition::new(-2000., -1500.),
            LogicalSize::new(1280., 800.),
        )
        .map_err(|_| "qqUnavailable")?;
    view.hide().map_err(|_| "qqUnavailable")?;
    if label == CATALOG {
        suppress_art(&view);
        crate::desktop::webview_memory(&view, true);
    }
    Ok(view)
}

struct Scoped(Webview);
impl Drop for Scoped {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

fn login_view(app: &AppHandle) -> Result<Webview> {
    if let Some(v) = app.get_webview(LOGIN) {
        return Ok(v);
    }
    panel(app, LOGIN, url("profile")?)
}

// After consent the original page owns the user interface state. Keep this
// exact WebView alive until the first read finishes, then release its renderer.
// Creating another page here can race the provider's profile hydration.
fn park_profile(view: &Webview) -> Result<()> {
    view.hide().map_err(|_| "qqUnavailable")?;
    view.set_zoom(1.).map_err(|_| "qqUnavailable")?;
    view.set_bounds(tauri::Rect {
        position: LogicalPosition::new(-2000., -1500.).into(),
        size: LogicalSize::new(1280., 800.).into(),
    })
    .map_err(|_| "qqUnavailable".to_string())
}

pub(super) fn close(app: &AppHandle, label: &str) {
    if let Some(view) = app.get_webview(label) {
        let _ = view.hide();
        let _ = view.close();
    }
}

fn signed(app: &AppHandle, service: &Service, yes: bool) -> Result<()> {
    service.account.store(yes, Ordering::Release);
    app.state::<Database>()
        .save(SIGNED, if yes { "1" } else { "0" })
}

#[tauri::command]
pub async fn qq_login(app: AppHandle, service: State<'_, Service>) -> Result<()> {
    let _lock = service.auth.lock().await;
    if let Some(view) = app.get_webview(LOGIN) {
        if !service.account.load(Ordering::Acquire) {
            view.navigate(url("profile")?).map_err(|_| "qqNetwork")?;
        }
    } else {
        login_view(&app)?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[tauri::command]
pub async fn qq_login_status(
    app: AppHandle,
    service: State<'_, Service>,
    bounds: Bounds,
) -> Result<Account> {
    let _lock = service.auth.lock().await;
    let view = app.get_webview(LOGIN).ok_or("qqClosed")?;
    let Ok(mut snapshot) = evaluate::<Account>(&view, PANEL, json!({"op":"login"})).await else {
        let _ = view.hide();
        return Ok(Account::default());
    };
    if !snapshot.in_profile || !snapshot.ready {
        let _ = view.hide();
        return Ok(Account::default());
    }
    if snapshot.signed_in {
        snapshot.avatar = super::favorites::avatar(&snapshot.avatar).unwrap_or_default();
        park_profile(&view)?;
        signed(&app, &service, true)?;
        return Ok(snapshot);
    }
    if snapshot.login {
        let Bounds {
            x,
            y,
            width,
            height,
        } = bounds;
        if [x, y, width, height]
            .iter()
            .any(|x| !x.is_finite() || *x < 0. || *x > 20000.)
        {
            return Err("qqUnavailable".into());
        }
        let zoom = (width / 710.).min(height / 440.).clamp(0.45, 1.);
        view.set_bounds(tauri::Rect {
            position: LogicalPosition::new(x.round(), y.round()).into(),
            size: LogicalSize::new(width.round(), height.round()).into(),
        })
        .map_err(|_| "qqUnavailable")?;
        view.set_zoom(zoom).map_err(|_| "qqUnavailable")?;
        view.show().map_err(|_| "qqUnavailable")?;
    } else {
        let _ = view.hide();
    }
    snapshot.avatar.clear();
    Ok(snapshot)
}

#[tauri::command]
pub async fn qq_close_login(app: AppHandle, service: State<'_, Service>) -> Result<()> {
    let _lock = service.auth.lock().await;
    if !service.account.load(Ordering::Acquire) {
        close(&app, LOGIN);
    }
    Ok(())
}

#[tauri::command]
pub async fn qq_resume(app: AppHandle, service: State<'_, Service>) -> Result<Option<Account>> {
    let _lock = service.auth.lock().await;
    if app.state::<Database>().setting(SIGNED)?.as_deref() != Some("1") {
        return Ok(None);
    }
    let mut ac = service
        .profile
        .run(async {
            let result = wait_account(&login_view(&app)?).await;
            if result.is_err() {
                close(&app, LOGIN);
            }
            result
        })
        .await?;
    signed(&app, &service, ac.signed_in)?;
    if !ac.signed_in {
        close(&app, LOGIN);
        return Ok(None);
    }
    ac.avatar = super::favorites::avatar(&ac.avatar).unwrap_or_default();
    Ok(Some(ac))
}

#[tauri::command]
pub async fn qq_logout(app: AppHandle, service: State<'_, Service>) -> Result<()> {
    let _lock = service.auth.lock().await;
    signed(&app, &service, false)?;
    app.state::<Player>().dispatch(Action::Disconnect)?;
    service.profile.stop().await?;
    service.catalog.stop().await?;
    service.exports.stop().await?;
    let _play = service.playback.lock().await;
    super::playback::close_player(&app);
    let view = login_view(&app)?;
    // Clear just the provider's WebView2 profile, never the primary Windnote
    // view or a system browser. There is no cookie or token export path.
    let cleared = view.clear_all_browsing_data().map_err(|_| "qqLogout");
    close(&app, LOGIN);
    service
        .registry
        .lock()
        .map_err(|_| "qqUnavailable")?
        .clear();
    cleared.map_err(str::to_string)
}

async fn wait_account(view: &Webview) -> Result<Account> {
    let start = Instant::now();
    let mut guest_since = None;
    while start.elapsed() < Duration::from_secs(17) {
        if let Ok(ac) = evaluate::<Account>(view, PANEL, json!({"op":"account"})).await
            && ac.ready
            && ac.in_profile
        {
            if ac.signed_in {
                return Ok(ac);
            }
            if ac.guest || ac.login {
                // The header is initially a guest even on a signed-in page.
                if guest_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(4)
                {
                    return Ok(ac);
                }
            } else {
                guest_since = None;
            }
        }
        sleep(Duration::from_millis(160)).await;
    }
    Err("qqNetwork".into())
}

async fn activate(v: &Webview, tab: &str) -> Result<bool> {
    let ok: bool = evaluate(v, PANEL, json!({"op":"tab","key":tab})).await?;
    if ok {
        sleep(Duration::from_millis(160)).await
    }
    Ok(ok)
}

async fn content(
    v: &Webview,
    kind: Kind,
    previous: Option<(&str, u16)>,
    require_account: bool,
) -> Result<Content> {
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < Duration::from_secs(15) {
        sleep(Duration::from_millis(
            if start.elapsed() < Duration::from_secs(1) {
                90
            } else {
                240
            },
        ))
        .await;
        let Ok(c) = evaluate::<Content>(v, PANEL, json!({"op":"read","kind":kind})).await else {
            continue;
        };
        if !c.account.ready {
            continue;
        }
        if c.account.login || require_account && c.account.guest && !c.account.signed_in {
            if start.elapsed() < Duration::from_secs(4) {
                continue;
            }
            return Err("qqSignIn".into());
        }
        if let Some((first, page)) = previous
            && (c.items.first().is_none_or(|x| x.mid == first)
                || c.current_page > 1 && c.current_page < page)
        {
            continue;
        }
        if !c.items.is_empty() || c.empty {
            return Ok(c);
        }
        if start.elapsed() > Duration::from_secs(4) {
            return Ok(Content { limited: true, ..c });
        }
        last = Some(c);
    }
    match last {
        Some(c) => Ok(Content { limited: true, ..c }),
        None => Err("qqNetwork".into()),
    }
}

async fn next(v: &Webview, kind: Kind, current: &Content) -> Result<Content> {
    if !current.has_more || !evaluate::<bool>(v, PANEL, json!({"op":"next"})).await? {
        return Err("qqLimit".into());
    }
    let first = current.items.first().ok_or("qqLimit")?.mid.as_str();
    content(v, kind, Some((first, current.current_page)), false).await
}

async fn collect(view: &Webview, kind: Kind) -> Result<(Vec<Song>, bool)> {
    let mut c = content(view, kind, None, true).await?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut limited = false;
    loop {
        let len = out.len();
        out.extend(
            c.items
                .iter()
                .filter(|s| seen.insert(s.mid.clone()))
                .cloned(),
        );
        limited |= c.limited;
        if !c.has_more {
            break;
        }
        if len == out.len() || out.len() >= 10000 {
            limited = true;
            break;
        }
        match next(view, kind, &c).await {
            Ok(items) => c = items,
            Err(e) if e == "qqSignIn" => return Err(e),
            Err(_) => {
                limited = true;
                break;
            }
        }
    }
    Ok((out, limited))
}

async fn load_library(v: &Webview, service: &Service, sequence: u64) -> Result<CloudLibrary> {
    let user = wait_account(v).await?;
    if !user.signed_in {
        return Err("qqSignIn".into());
    }
    let mut out = CloudLibrary {
        name: user.name,
        avatar: super::favorites::avatar(&user.avatar).unwrap_or_default(),
        membership: user.membership,
        ..Default::default()
    };
    crate::desktop::webview_memory(v, true);
    let _ = activate(v, "favorites").await?;
    let _ = activate(v, "song").await?;
    let (preview, partial) = collect(v, Kind::Song).await?;
    // The display name and avatar often appear after the account header.
    if let Ok(profile) = evaluate::<Account>(v, PANEL, json!({"op":"account"})).await
        && profile.signed_in
    {
        if !profile.name.is_empty() {
            out.name = profile.name;
        }
        if let Some(url) = super::favorites::avatar(&profile.avatar) {
            out.avatar = url;
        }
        if profile.membership != Membership::Unknown {
            out.membership = profile.membership;
        }
    }

    let publish = |batch: &super::favorites::Favorites| {
        if !service.account.load(Ordering::Acquire) {
            return;
        }
        let mut sample = batch.items.clone();
        if service.register(&mut sample).is_err() {
            return;
        }
        use tauri::Emitter;
        let _ = v.app_handle().emit_to(
            tauri::EventTarget::webview("main"),
            "qq-preview",
            json!({
                "sequence":sequence, "name":batch.name, "avatar":batch.avatar,
                "membership":batch.membership, "favorites":sample, "total":batch.total
            }),
        );
    };
    // Tab selection mutates the shared DOM, so keep the two list reads
    // ordered but overlap both with independent, authenticated paging.
    let pages = super::favorites::load(v, preview.clone(), partial, None, &out.name, publish);
    let playlists = async {
        // QQ currently uses either a nested playlist tab under favourites or
        // a dedicated "collected" tab. Read only rendered collections.
        if activate(v, "collected").await? || activate(v, "playlist").await? {
            let (lists, partial) = collect(v, Kind::Playlist).await?;
            out.collected = lists;
            out.limited |= partial;
        } else {
            out.limited = true
        }
        if activate(v, "created").await? {
            let (lists, partial) = collect(v, Kind::Playlist).await?;
            out.playlists = lists;
            out.limited |= partial;
        } else {
            out.limited = true
        }

        Ok::<(), String>(())
    };
    let (mut result, lists) = futures_util::future::join(pages, playlists).await;
    if let Err(err) = lists {
        if err == "qqSignIn" {
            return Err(err);
        }
        out.limited = true;
    }
    // Some accounts need an owner's playlist to identify their directory.
    if !result.verified
        && let Some(owner) = out.playlists.first()
    {
        result = super::favorites::load(v, preview, partial, Some(owner), &out.name, publish).await;
    }
    merge_lists(&mut out, &mut result);
    if result.membership != Membership::Unknown {
        out.membership = result.membership;
    }
    if out.name.is_empty() || matches!(out.name.as_str(), "头像" | "用户头像" | "QQ音乐用户")
    {
        out.name = result.name;
    }
    if out.avatar.is_empty() {
        out.avatar = result.avatar;
    }
    out.favorites_limited = result.limited;
    out.favorites_total = result.total.max(result.items.len());
    out.favorites = result.items;
    service.register(&mut out.favorites)?;
    if checking_connection() {
        let lists = out.playlists.iter().chain(&out.collected);
        let mut art = lists.clone().filter_map(|item| item.art.as_ref());
        eprintln!(
            "library membership={} lists={} covers={} descriptions={} fees={}",
            out.membership != Membership::Unknown,
            lists.count() > 0,
            art.clone().any(|a| !a.cover.is_empty()),
            art.any(|a| !a.description.is_empty()),
            out.favorites.iter().any(|s| s.vip || s.vip_download)
        );
    }
    Ok(out)
}

fn merge_lists(out: &mut CloudLibrary, result: &mut super::favorites::Favorites) {
    // Prefer complete provider summaries. The DOM may still contain the
    // previous tab while the selected profile section is hydrating.
    let mut ids = std::collections::HashSet::new();
    let saved_ids: std::collections::HashSet<_> =
        result.saved.iter().map(|s| s.mid.clone()).collect();
    out.playlists.retain(|s| !saved_ids.contains(&s.mid));
    out.playlists.append(&mut result.created);
    out.collected.append(&mut result.saved);
    // A provider directory number is not a playlist id. Exclude the real id(s)
    // of directory 201 even if the DOM rendered the list on another tab.
    // A title match is only a fallback when both sources lack directory ids.
    if result.likes_ids.is_empty() {
        for row in &out.playlists {
            if row.title.trim() == "我喜欢"
                && !result.user_directories.contains(&row.mid)
                && let Ok(id) = row.mid.parse::<u64>()
                && id > 0
            {
                result.likes_ids.insert(row.mid.clone());
                break;
            }
        }
    }
    out.likes_ids = result.likes_ids.iter().cloned().collect();
    out.likes_ids.sort();
    out.limited |= result.lists_limited;
    for group in [&mut out.playlists, &mut out.collected] {
        group.retain(|s| {
            !result.likes_ids.contains(&s.mid)
                && s.mid.parse::<u64>().is_ok_and(|id| id > 0)
                && ids.insert(s.mid.clone())
        });
    }
    for item in out.playlists.iter_mut().chain(&mut out.collected) {
        if let Some(art) = &mut item.art {
            art.sanitize();
        }
        if let Some(extra) = result.artwork.remove(&item.mid) {
            let art = item.art.get_or_insert_with(Default::default);
            if !extra.cover.is_empty() {
                art.cover = extra.cover;
            }
            if !extra.description.is_empty() {
                art.description = extra.description;
            }
        }
    }
}

#[tauri::command]
pub async fn qq_sync(
    app: AppHandle,
    sequence: u64,
    service: State<'_, Service>,
) -> Result<CloudLibrary> {
    let result = service
        .profile
        .run(async {
            if !service.account.load(Ordering::Acquire) {
                return Err("qqSignIn".into());
            }
            let profile = Scoped(login_view(&app)?);
            timeout(
                Duration::from_secs(120),
                load_library(&profile.0, &service, sequence),
            )
            .await
            .map_err(|_| "qqNetwork")?
        })
        .await;
    if result.as_ref().is_err_and(|e| e == "qqSignIn") {
        signed(&app, &service, false)?
    }
    result
}

fn target(kind: Kind, keyword: &str) -> Result<Url> {
    match kind {
        Kind::AlbumSongs => url(&format!("albumDetail/{keyword}")),
        Kind::SingerSongs => url(&format!("singer/{keyword}")),
        Kind::Detail => url(&format!("playlist/{keyword}")),
        _ => {
            let mut result = url("search")?;
            result.query_pairs_mut().append_pair("w", keyword);
            Ok(result)
        }
    }
}

pub(super) async fn browse(
    app: &AppHandle,
    service: &Service,
    kind: Kind,
    keyword: &str,
    page: u16,
) -> Result<Page> {
    let connected = service.account.load(Ordering::Acquire);
    let result = service
        .catalog
        .run(async {
            if connected && !service.account.load(Ordering::Acquire) {
                return Err("qqClosed".into());
            }
            timeout(
                Duration::from_secs(45),
                browse_page(app, service, kind, keyword, page),
            )
            .await
            .map_err(|_| "qqNetwork")?
        })
        .await;
    if connected && result.as_ref().is_err_and(|e| e == "qqSignIn") {
        signed(app, service, false)?;
    }
    result
}

async fn browse_page(
    app: &AppHandle,
    service: &Service,
    kind: Kind,
    keyword: &str,
    page: u16,
) -> Result<Page> {
    // Keep the metadata request and its signed-in fallback in the same
    // cancellable operation, so a late response cannot abort the next tab.
    if matches!(
        kind,
        Kind::Song | Kind::Singer | Kind::Album | Kind::Playlist
    ) && let Ok(result) = super::catalog::search(&service.client, kind, keyword, page).await
    {
        return Ok(result);
    }
    let catalog = Scoped(panel(app, CATALOG, target(kind, keyword)?)?);
    let view = &catalog.0;
    let mut c = content(view, Kind::Song, None, false).await?;
    if kind == Kind::Song && c.available.iter().any(|tab| tab == "song") {
        // The default search surface may only be a composite preview.
        if activate(view, "song").await? {
            c = content(view, kind, None, false).await?;
        }
    } else if !kind.songs() {
        let tab = match kind {
            Kind::Playlist => "playlist",
            Kind::Album => "album",
            _ => "singer",
        };
        if !c.available.iter().any(|x| x == tab) || !activate(view, tab).await? {
            if page > 1 || kind == Kind::Playlist {
                return Err("qqUnavailable".into());
            }
            return super::catalog::suggest(&service.client, kind, keyword).await;
        }
        c = content(view, kind, None, false).await?;
    }
    // A numbered pager can jump straight to the requested page. If only
    // "next" is available, keep the ordered, verified DOM fallback.
    if page > 2
        && let Some(first) = c.items.first()
        && evaluate::<bool>(view, PANEL, json!({"op":"jumpPage","page":page})).await?
    {
        c = content(view, kind, Some((&first.mid, page)), false).await?;
    } else {
        for _ in 1..page {
            c = next(view, kind, &c).await?;
        }
    }
    Ok(Page {
        items: c.items,
        has_more: c.has_more,
        limited: c.limited,
        name: c.page_title,
        art: c.art,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_likes_are_removed_after_dom_and_directory_merge() {
        let row = |mid: &str, title: &str| Song {
            mid: mid.into(),
            title: title.into(),
            ..Default::default()
        };
        for identified in [false, true] {
            let mut cloud = CloudLibrary {
                playlists: vec![
                    row("501", "我喜欢"),
                    row("500", " 我喜欢 "),
                    row("502", "我喜欢听"),
                    row("503", "本地上传"),
                ],
                collected: vec![row("504", "我喜欢")],
                ..Default::default()
            };
            let mut profile = super::super::favorites::Favorites::default();
            profile.user_directories.insert("501".into());
            if identified {
                profile.likes_ids.insert("500".into());
                cloud.playlists[1].title = "Likes".into();
            }
            merge_lists(&mut cloud, &mut profile);
            assert_eq!(cloud.likes_ids, ["500"]);
            assert_eq!(
                cloud
                    .playlists
                    .iter()
                    .map(|s| s.mid.as_str())
                    .collect::<Vec<_>>(),
                ["501", "502", "503"]
            );
            assert_eq!(cloud.collected.len(), 1);
        }
    }
    #[test]
    fn profile_summaries_restore_hidden_rows_and_separate_stale_rendered_tabs() {
        let row = |id: &str| Song {
            mid: id.into(),
            title: "Test".into(),
            ..Default::default()
        };
        let mut cloud = CloudLibrary {
            playlists: vec![row("11"), row("13")],
            collected: vec![row("11"), row("13")],
            ..Default::default()
        };
        let mut profile = super::super::favorites::Favorites::default();
        profile.created.push(row("12"));
        profile.saved.extend([row("13"), row("14")]);
        merge_lists(&mut cloud, &mut profile);
        assert_eq!(
            cloud
                .playlists
                .iter()
                .map(|s| s.mid.as_str())
                .collect::<Vec<_>>(),
            ["11", "12"]
        );
        assert_eq!(
            cloud
                .collected
                .iter()
                .map(|s| s.mid.as_str())
                .collect::<Vec<_>>(),
            ["13", "14"]
        );
    }
    #[test]
    fn only_provider_pages_are_allowed() {
        for input in [
            "https://y.qq.com.evil.org/n/ryqq/player",
            "file:///n/ryqq_v2/player",
            "https://a@y.qq.com/n/ryqq/profile",
            "http://y.qq.com/n/ryqq/player",
            "https://y.qq.com:9000/n/ryqq/player",
            "https://y.qq.com/redirect",
        ] {
            assert!(!allowed(&Url::parse(input).unwrap()));
        }
        let search = target(Kind::Song, "a&b = 彩虹 #").unwrap();
        assert!(allowed(&search));
        assert_eq!(search.query_pairs().count(), 1);
        assert_eq!(search.query_pairs().next().unwrap().1, "a&b = 彩虹 #");
        assert!(allowed(&target(Kind::Detail, "98765").unwrap()));
    }
    #[test]
    fn account_and_list_deserialize_together() {
        let content:Content=serde_json::from_value(json!({"signedIn":true,"inProfile":true,"ready":true,"items":[{"mid":"123","title":"T"}],"hasMore":true})).unwrap();
        assert!(content.account.signed_in && content.has_more);
        assert_eq!(content.items.len(), 1);
    }
}
