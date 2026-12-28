//! Public metadata. No account cookies, provider credentials or audio URLs.
use super::{Kind, Page, Song, valid_id};
use crate::library::Result;
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
const LIMIT: usize = 3 * 1024 * 1024;
const PAGE_SIZE: usize = 60;

async fn get(request: RequestBuilder) -> Result<Value> {
    let mut response = request
        .send()
        .await
        .map_err(|_| "qqNetwork")?
        .error_for_status()
        .map_err(|_| "qqNetwork")?;
    if response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err("qqFormat".into());
    }
    let mut bytes = Vec::new();
    while let Some(b) = response.chunk().await.map_err(|_| "qqNetwork")? {
        if b.len() > LIMIT - bytes.len() {
            return Err("qqFormat".into());
        }
        bytes.extend_from_slice(&b);
    }
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "qqFormat")?;
    if data["code"] != 0 {
        return Err("qqUnavailable".into());
    }
    Ok(data)
}

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .trim()
        .replace("<em class=\"keyword\">", "")
        .replace("<em>", "")
        .replace("</em>", "")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn field(data: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| text(&data[key]))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

fn search_type(kind: Kind) -> Result<(u8, &'static str)> {
    match kind {
        Kind::Song => Ok((0, "song")),
        Kind::Singer => Ok((1, "singer")),
        Kind::Album => Ok((2, "album")),
        Kind::Playlist => Ok((3, "songlist")),
        _ => Err("invalidQuery".into()),
    }
}

const SEARCH_SIZE: usize = 30;
const SEARCH: &str = "music.search.SearchCgiService";

// Only request a page of public catalogue metadata. Smartbox suggestions are
// incomplete and must not be used as a cursor into the ranked search results.
pub(super) async fn search(client: &Client, kind: Kind, keyword: &str, page: u16) -> Result<Page> {
    let (category, _) = search_type(kind)?;
    let data = get(client.post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .timeout(std::time::Duration::from_secs(4))
        .json(&json!({(SEARCH):{
            "module":SEARCH,"method":"DoSearchForQQMusicDesktop",
            "param":{"query":keyword, "search_type":category, "page_num":page, "num_per_page":SEARCH_SIZE}
        }}))).await?;
    parse_search(&data[SEARCH], kind, page)
}

fn parse_search(reply: &Value, kind: Kind, page: u16) -> Result<Page> {
    if reply["code"] != 0 {
        return Err("qqUnavailable".into());
    }
    let data = &reply["data"];
    if data["meta"]["is_filter"].as_i64().is_some_and(|n| n < 0)
        || data["meta"]["is_filter"]
            .as_str()
            .is_some_and(|s| s.starts_with('-'))
    {
        return Err("qqUnavailable".into());
    }
    let (_, group) = search_type(kind)?;
    let rows = data["body"][group]["list"].as_array().ok_or("qqFormat")?;
    let mut items = if kind == Kind::Song {
        tracks(rows)
    } else {
        rows.iter()
            .filter_map(|row| {
                let (mid, title, artist) = match kind {
                    Kind::Album => (
                        field(row, &["albumMID", "albumMid", "mid", "albummid"]),
                        field(row, &["albumName", "name", "title"]),
                        artists(&row["singer_list"]),
                    ),
                    Kind::Singer => (
                        field(row, &["singerMID", "singerMid", "mid", "singer_mid"]),
                        field(row, &["singerName", "name", "title", "singer_name"]),
                        String::new(),
                    ),
                    Kind::Playlist => (
                        number(&row["dissid"])
                            .or_else(|| number(&row["tid"]))
                            .filter(|&id| id > 0)?
                            .to_string(),
                        field(row, &["dissname", "title", "name"]),
                        field(&row["creator"], &["name", "nick"]),
                    ),
                    _ => return None,
                };
                let mut art = super::Artwork {
                    cover: field(row, &["imgurl", "avatar", "picurl", "cover"]),
                    description: field(row, &["introduction", "desc"]),
                };
                art.sanitize();
                let item = Song {
                    album_mid: if kind == Kind::Album {
                        mid.clone()
                    } else {
                        String::new()
                    },
                    mid,
                    title,
                    artist,
                    art: (!art.cover.is_empty() || !art.description.is_empty())
                        .then(|| Box::new(art)),
                    ..Default::default()
                };
                item.validate().ok().map(|_| item)
            })
            .collect()
    };
    if items.is_empty() && (page == 1 || !rows.is_empty()) {
        return Err("qqFormat".into());
    }
    let mut seen = std::collections::HashSet::new();
    items.retain(|s| seen.insert(s.mid.clone()));
    let meta = &data["meta"];
    let more = number(&meta["nextpage"]).is_some_and(|n| n > 0)
        || number(&meta["sum"]).map_or(rows.len() >= SEARCH_SIZE, |n| {
            n > u64::from(page) * SEARCH_SIZE as u64
        });
    Ok(Page {
        has_more: page < 200 && !items.is_empty() && more,
        items,
        ..Default::default()
    })
}

fn suggestions(data: &Value, kind: Kind) -> Result<Page> {
    let group = match kind {
        Kind::Song => "song",
        Kind::Album => "album",
        Kind::Singer => "singer",
        _ => return Err("invalidQuery".into()),
    };
    let entries = data["data"][group]["itemlist"]
        .as_array()
        .ok_or("qqFormat")?;
    let items = entries
        .iter()
        .filter_map(|item| {
            let mid = text(&item["mid"]);
            let song = Song {
                album_mid: if kind == Kind::Album {
                    mid.clone()
                } else {
                    String::new()
                },
                mid,
                title: text(&item["name"]),
                artist: text(&item["singer"]),
                ..Default::default()
            };
            song.validate().ok().map(|_| song)
        })
        .collect();
    Ok(Page {
        items,
        limited: true,
        ..Default::default()
    })
}

pub(super) async fn suggest(client: &Client, kind: Kind, keyword: &str) -> Result<Page> {
    let data = get(client
        .get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
        .query(&[
            ("format", "json"),
            ("key", keyword),
            ("inCharset", "utf-8"),
            ("outCharset", "utf-8"),
        ]))
    .await?;
    let mut page = suggestions(&data, kind)?;
    if kind == Kind::Song && !page.items.is_empty() {
        let ids: Vec<_> = data["data"]["song"]["itemlist"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| number(&e["id"]))
            .take(20)
            .collect();
        if !ids.is_empty() {
            let extra = json!({"comm":{"format":"json","ct":24,"cv":0},"info":{
                "module":"music.trackInfo.UniformRuleCtrl","method":"CgiGetTrackInfo",
                "param":{"ids":ids,"types":vec![0;ids.len()]}
            }});
            // Enrichment is best-effort and must not erase usable search results.
            if let Ok(detail) = get(client
                .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
                .timeout(std::time::Duration::from_millis(900))
                .query(&[("data", extra.to_string())]))
            .await
                && let Some(rows) = detail["info"]["data"]["tracks"].as_array()
            {
                enrich(&mut page, rows);
            }
        }
    }
    Ok(page)
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn enrich(page: &mut Page, rows: &[Value]) {
    for detail in tracks(rows) {
        if let Some(song) = page.items.iter_mut().find(|s| s.mid == detail.mid) {
            *song = detail
        }
    }
}

pub(super) async fn collection(client: &Client, kind: Kind, id: &str, page: u16) -> Result<Page> {
    let offset = usize::from(page - 1) * PAGE_SIZE;
    let query = match kind {
        Kind::AlbumSongs => {
            json!({"module":"music.musichallAlbum.AlbumSongList","method":"GetAlbumSongList","param":{"albumMid":id,"begin":offset,"num":PAGE_SIZE}})
        }
        Kind::SingerSongs => {
            json!({"module":"musichall.song_list_server","method":"GetSingerSongList","param":{"singerMid":id,"begin":offset,"num":PAGE_SIZE,"order":1}})
        }
        _ => return Err("invalidQuery".into()),
    };
    let data = json!({"comm":{"format":"json","ct":24,"cv":0},"result":query});
    let result = get(client
        .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .query(&[("data", data.to_string())]))
    .await?;
    if result["result"]["code"] != 0 {
        return Err("qqUnavailable".into());
    }
    let data = &result["result"]["data"];
    let rows: Vec<_> = data["songList"]
        .as_array()
        .ok_or("qqFormat")?
        .iter()
        .map(|s| s["songInfo"].clone())
        .collect();
    let total = number(&data["totalNum"]).unwrap_or_default() as usize;
    Ok(Page {
        items: tracks(&rows),
        has_more: !rows.is_empty() && offset + rows.len() < total,
        ..Default::default()
    })
}

fn playlist_art(data: &Value) -> super::Artwork {
    let info = &data["dirinfo"];
    let album = text(&data["songlist"][0]["album"]["mid"]);
    let mut art = super::Artwork {
        cover: ["picurl", "logo", "cover", "picurl_big", "cover_url"]
            .iter()
            .find_map(|key| super::favorites::avatar(&text(&info[key])))
            .unwrap_or_else(|| {
                if valid_id(&album) {
                    format!("https://y.gtimg.cn/music/photo_new/T002R150x150M000{album}.jpg")
                } else {
                    String::new()
                }
            }),
        description: ["desc", "description", "disstitle_desc", "introduction"]
            .iter()
            .map(|key| text(&info[key]))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .replace("<br/>", " ")
            .replace("<br />", " ")
            .replace("<br>", " "),
    };
    art.sanitize();
    art
}

// Request only the visible sidebar rows. An incomplete or private list is
// omitted without hiding its neighbours or retaining a second WebView.
pub(super) async fn sidebar_art(
    client: &Client,
    ids: &[String],
) -> Result<std::collections::HashMap<String, super::Artwork>> {
    if ids.is_empty() || ids.len() > 8 {
        return Err("invalidQuery".into());
    }
    let mut payload = json!({"comm":{"format":"json","ct":24,"cv":0}});
    for (index, id) in ids.iter().enumerate() {
        let tid = id
            .parse::<u64>()
            .ok()
            .filter(|&x| x > 0 && x.to_string() == *id)
            .ok_or("invalidQuery")?;
        payload[format!("list{index}")] = json!({
            "module":"music.srfDissInfo.DissInfo","method":"CgiGetDiss",
            "param":{"disstid":tid,"song_begin":0,"song_num":1}
        });
    }
    let data = get(client
        .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .timeout(std::time::Duration::from_secs(5))
        .query(&[("data", payload.to_string())]))
    .await?;
    Ok(collect_art(&data, ids))
}

fn collect_art(data: &Value, ids: &[String]) -> std::collections::HashMap<String, super::Artwork> {
    ids.iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let item = &data[format!("list{index}")];
            let fields = &item["data"];
            if item["code"] != 0 || !fields["dirinfo"].is_object() {
                return None;
            }
            let art = playlist_art(fields);
            (!art.cover.is_empty() || !art.description.is_empty()).then(|| (id.clone(), art))
        })
        .collect()
}

fn parse_playlist(data: &Value, offset: usize) -> Result<Page> {
    if data["list"]["code"] != 0 {
        return Err("qqUnavailable".into());
    }
    let data = &data["list"]["data"];
    let rows = data["songlist"].as_array().ok_or("qqFormat")?;
    let items = tracks(rows);
    let total = number(&data["total_song_num"])
        .or_else(|| number(&data["dirinfo"]["songnum"]))
        .unwrap_or_default() as usize;
    Ok(Page {
        items,
        name: text(&data["dirinfo"]["title"]),
        art: Some(playlist_art(data)),
        has_more: !rows.is_empty()
            && (total > offset + rows.len() || data["hasmore"] == 1 || data["hasmore"] == true),
        limited: rows.len() < PAGE_SIZE && total > offset + rows.len(),
    })
}

fn artists(data: &Value) -> String {
    data.as_array()
        .into_iter()
        .flatten()
        .map(|v| field(v, &["name", "singerName", "singer_name"]))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

fn tracks(rows: &[Value]) -> Vec<Song> {
    rows.iter()
        .filter_map(|s| {
            let album_mid = text(&s["album"]["mid"]);
            let song = Song {
                mid: text(&s["mid"]),
                title: field(s, &["title", "name"]),
                artist: artists(&s["singer"]),
                album: text(&s["album"]["name"]),
                album_mid: if valid_id(&album_mid) {
                    album_mid
                } else {
                    String::new()
                },
                duration: s["interval"].as_f64().unwrap_or_default(),
                vip: number(&s["pay"]["pay_play"]) == Some(1)
                    || number(&s["pay"]["payplay"]) == Some(1),
                vip_download: number(&s["pay"]["pay_down"]) == Some(1)
                    || number(&s["pay"]["paydownload"]) == Some(1),
                ..Default::default()
            };
            song.validate().ok().map(|_| song)
        })
        .collect()
}

pub(super) async fn chart(client: &Client, id: &str, page: u16) -> Result<Page> {
    let offset = usize::from(page - 1) * PAGE_SIZE;
    let payload = json!({"comm":{"format":"json","ct":24,"cv":0},"chart":{
        "module":"musicToplist.ToplistInfoServer","method":"GetDetail",
        "param":{"topid":id.parse::<u16>().map_err(|_|"invalidQuery")?,"offset":offset,"num":PAGE_SIZE}
    }});
    let data = get(client
        .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .query(&[("data", payload.to_string())]))
    .await?;
    if data["chart"]["code"] != 0 {
        return Err("qqUnavailable".into());
    }
    let data = &data["chart"]["data"];
    let rows = data["songInfoList"].as_array().ok_or("qqFormat")?;
    let total = number(&data["data"]["totalNum"]).unwrap_or_default() as usize;
    Ok(Page {
        items: tracks(rows),
        name: text(&data["data"]["updateTime"]),
        has_more: !rows.is_empty() && offset + rows.len() < total,
        limited: false,
        art: None,
    })
}

pub(super) async fn playlist(client: &Client, id: &str, page: u16) -> Result<Page> {
    let offset = usize::from(page - 1) * PAGE_SIZE;
    let data = json!({"comm":{"format":"json","ct":24,"cv":0},"list":{
        "module":"music.srfDissInfo.DissInfo","method":"CgiGetDiss",
        "param":{"disstid":id.parse::<u64>().map_err(|_|"invalidQuery")?,"song_begin":offset,"song_num":PAGE_SIZE}
    }});
    let response = get(client
        .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .query(&[("data", data.to_string())]))
    .await?;
    parse_playlist(&response, offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_reads_complete_pages_and_rejects_filtered_previews() {
        let mut reply = json!({"code":0,"data":{"meta":{"sum":61},"body":{
            "song":{"list":[{"mid":"a","name":"<em>A</em>"},{"mid":"b","title":"B"},{"mid":"b","title":"duplicate"}]},
            "album":{"list":[{"albumName":"Record","albumMID":"alb"}]},
            "singer":{"list":[{"name":"Name","mid":"art"}]},
            "songlist":{"list":[{"dissid":521,"dissname":"List"}]}
        }}});
        let page = parse_search(&reply, Kind::Song, 1).unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].title, "A");
        assert!(page.has_more);
        assert!(!parse_search(&reply, Kind::Song, 3).unwrap().has_more);
        for (kind, id) in [
            (Kind::Album, "alb"),
            (Kind::Playlist, "521"),
            (Kind::Singer, "art"),
        ] {
            assert_eq!(parse_search(&reply, kind, 1).unwrap().items[0].mid, id);
        }
        reply["data"]["meta"]["is_filter"] = json!(-2);
        assert!(parse_search(&reply, Kind::Song, 1).is_err());
    }
    #[test]
    fn sidebar_shows_metadata_only_for_successful_lists() {
        let data = json!({
            "list0":{"code":0,"data":{"dirinfo":{"logo":"//qpic.y.qq.com/music_cover/test/300","desc":"  One &amp; two <br />  3 "}}},
            "list1":{"code":1,"data":{"dirinfo":{"desc":"ignore"}}},
            "list2":{"code":0,"data":{"dirinfo":{"logo":"https://not-qq.invalid/example"},"songlist":[{"album":{"mid":"Art1"}}]}},
            "list3":{"code":0,"data":{"dirinfo":{"logo":"file:///a"}}}
        });
        let items = collect_art(&data, &["12", "34", "56", "78"].map(str::to_owned));
        assert_eq!(items.len(), 2);
        assert_eq!(
            items["12"].cover,
            "https://qpic.y.qq.com/music_cover/test/300"
        );
        assert_eq!(items["12"].description, "One & two 3");
        assert!(items["56"].cover.ends_with("M000Art1.jpg"));
    }

    #[test]
    fn parses_public_suggestions_without_accepting_urls() {
        let d = json!({"data":{"song":{"itemlist":[{"name":"A &amp; B","mid":"m1","singer":"C"},{"name":"invalid","mid":"https://bad/"}]}}});
        let page = suggestions(&d, Kind::Song).unwrap();
        assert!(page.limited);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "A & B");
        assert!(suggestions(&d, Kind::Singer).is_err());
    }
    #[test]
    fn matches_details_by_mid_and_preserves_partial_results() {
        assert_eq!(number(&json!("390898")), Some(390898));
        assert_eq!(number(&json!(390898)), Some(390898));
        assert_eq!(number(&json!("390898.0")), None);
        let data =
            json!({"data":{"song":{"itemlist":[{"name":"A","mid":"a"},{"name":"B","mid":"b"}]}}});
        let mut page = suggestions(&data, Kind::Song).unwrap();
        enrich(
            &mut page,
            &[
                json!({"mid":"b","title":"B","interval":123}),
                json!({"mid":"other","title":"Not requested"}),
            ],
        );
        assert_eq!(page.items[0].title, "A");
        assert_eq!(page.items[1].duration, 123.);
    }
    #[test]
    fn parses_playlists_with_pagination() {
        let d = json!({"list":{"code":0,"data":{"dirinfo":{"songnum":2,"title":"Collection"},"songlist":[{"mid":"A3","title":"Song","interval":60,"singer":[{"name":"A"},{"name":"B"}],"album":{"mid":"ab","name":"Record"}}]}}});
        let page = parse_playlist(&d, 0).unwrap();
        assert!(page.has_more);
        assert_eq!(page.items[0].artist, "A / B");
        assert_eq!(page.items[0].duration, 60.);
        assert!(!parse_playlist(&d, 1).unwrap().has_more);
    }
}
