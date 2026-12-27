//! Accès réseau : AniList pour le catalogue, MyAnimeList (via Tenrai ou Jikan) pour les notes.
//! Chaque réponse est gardée sur disque ; hors connexion, la dernière copie est utilisée.
use crate::{
    model::*,
    store::{Entry, Status, write_atomic},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::PathBuf,
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

pub type Res<T> = Result<T, String>;
const MIN: u64 = 60;
const HOUR: u64 = 60 * MIN;
pub const DAY: u64 = 24 * HOUR;

/// Fenêtre glissante : au plus `max` requêtes par période.
struct Limiter {
    max: usize,
    period: Duration,
    sent: Mutex<VecDeque<Instant>>,
}

impl Limiter {
    fn new(max: usize, period: Duration) -> Self {
        Limiter { max, period, sent: Mutex::new(VecDeque::new()) }
    }
    fn wait(&self) {
        loop {
            let pause = {
                let mut q = self.sent.lock().unwrap();
                while q.front().is_some_and(|t| t.elapsed() >= self.period) {
                    q.pop_front();
                }
                if q.len() < self.max {
                    q.push_back(Instant::now());
                    return;
                }
                self.period.saturating_sub(q[0].elapsed())
            };
            sleep(pause + Duration::from_millis(10));
        }
    }
}

pub struct Api {
    pub agent: ureq::Agent,
    cache: PathBuf,
    anilist: Limiter,
    mal: Limiter,
}

pub struct Home {
    pub trending: Vec<Media>,
    pub season: Vec<Media>,
    pub upcoming: Vec<Media>,
    pub top: Vec<Media>,
    pub movies: Vec<Media>,
}

#[derive(Clone, PartialEq, Default)]
pub struct Filters {
    pub search: String,
    pub genres: Vec<String>,
    pub format: String,
    pub status: String,
    pub season: String,
    pub year: Option<i32>,
    pub min_score: u32,
    pub sort: usize,
}

pub const SORTS: [(&str, &str); 6] = [
    ("POPULARITY_DESC", "Popularité"),
    ("SCORE_DESC", "Meilleures notes"),
    ("TRENDING_DESC", "Tendance"),
    ("START_DATE_DESC", "Plus récents"),
    ("FAVOURITES_DESC", "Coups de cœur"),
    ("TITLE_ROMAJI", "Titre"),
];

pub fn current_season(offset: i32) -> (&'static str, i32) {
    use chrono::Datelike;
    let d = chrono::Local::now();
    let n = d.year() * 4 + (d.month0() / 3) as i32 + offset;
    (SEASONS[n.rem_euclid(4) as usize].0, n.div_euclid(4))
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

impl Api {
    pub fn new(cache: PathBuf) -> Api {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .https_only(true)
            .user_agent(concat!("AniRust/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Api {
            agent,
            cache,
            anilist: Limiter::new(26, Duration::from_secs(60)),
            mal: Limiter::new(3, Duration::from_millis(1100)),
        }
    }

    /// Envoie la requête, attend et recommence si le service demande de ralentir.
    fn send(&self, url: &str, body: Option<&str>, limiter: &Limiter) -> Res<Value> {
        for attempt in 0..3 {
            limiter.wait();
            let sent = match body {
                Some(b) => self.agent.post(url).header("Content-Type", "application/json").header("Accept", "application/json").send(b),
                None => self.agent.get(url).call(),
            };
            let mut res = sent.map_err(|_| "Connexion impossible. Vérifiez votre accès à Internet.".to_owned())?;
            let code = res.status().as_u16();
            if code == 429 && attempt < 2 {
                let secs = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(2);
                sleep(Duration::from_secs(u64::clamp(secs, 1, 60)));
                continue;
            }
            let bytes = res.body_mut().with_config().limit(30 << 20).read_to_vec().map_err(|_| "Réponse interrompue.".to_owned())?;
            return match code {
                200 => serde_json::from_slice(&bytes).map_err(|_| "Réponse illisible du service.".into()),
                404 => Err("Introuvable.".into()),
                429 => Err("Trop de demandes à la fois. Réessayez dans une minute.".into()),
                _ => Err(format!("Le service a répondu par une erreur ({code}).")),
            };
        }
        Err("Le service ne répond pas.".into())
    }

    fn cached(&self, key: &str, ttl: u64, fetch: impl FnOnce() -> Res<Value>) -> Res<Value> {
        let path = self.cache.join("api").join(hash(key));
        let read = || fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let age = fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_some_and(|a| a.as_secs() < ttl)
            && let Some(v) = read()
        {
            return Ok(v);
        }
        match fetch() {
            Ok(v) => {
                let _ = write_atomic(&path, v.to_string().as_bytes());
                Ok(v)
            }
            Err(e) => read().ok_or(e),
        }
    }

    fn graphql(&self, query: &str, vars: Value, ttl: u64) -> Res<Value> {
        let body = json!({"query": query.replace("$F", MEDIA_FIELDS), "variables": vars}).to_string();
        let fetch = || {
            let v = self.send("https://graphql.anilist.co", Some(&body), &self.anilist)?;
            if v["data"].is_null() { Err("AniList n'a rien renvoyé.".into()) } else { Ok(v["data"].clone()) }
        };
        if ttl == 0 { fetch() } else { self.cached(&body, ttl, fetch) }
    }

    fn mal(&self, path: &str, ttl: u64) -> Res<Value> {
        self.cached(&format!("mal/{path}"), ttl, || {
            let mut last = String::new();
            for base in ["https://api.tenrai.org/v1", "https://api.jikan.moe/v4"] {
                match self.send(&format!("{base}/{path}"), None, &self.mal) {
                    Ok(v) if !v["data"].is_null() => return Ok(v),
                    Ok(_) => last = "Réponse vide de MyAnimeList.".into(),
                    Err(e) => last = e,
                }
            }
            Err(last)
        })
    }

    pub fn home(&self, force: bool) -> Res<Home> {
        let ((s1, y1), (s2, y2)) = (current_season(0), current_season(1));
        let q = format!(
            "{{trending:Page(perPage:24){{media(type:ANIME,isAdult:false,sort:TRENDING_DESC){{$F description}}}}
            season:Page(perPage:24){{media(type:ANIME,isAdult:false,season:{s1},seasonYear:{y1},sort:POPULARITY_DESC){{$F}}}}
            upcoming:Page(perPage:24){{media(type:ANIME,isAdult:false,season:{s2},seasonYear:{y2},sort:POPULARITY_DESC){{$F}}}}
            top:Page(perPage:24){{media(type:ANIME,isAdult:false,sort:SCORE_DESC){{$F}}}}
            movies:Page(perPage:24){{media(type:ANIME,isAdult:false,format:MOVIE,sort:POPULARITY_DESC){{$F}}}}}}"
        );
        // Une durée d'une seconde ignore la copie récente mais la garde en secours.
        let v = self.graphql(&q, json!({}), if force { 1 } else { HOUR })?;
        let get = |k: &str| Media::list(&v[k]["media"]);
        Ok(Home { trending: get("trending"), season: get("season"), upcoming: get("upcoming"), top: get("top"), movies: get("movies") })
    }

    pub fn browse(&self, f: &Filters, page: u32) -> Res<(Vec<Media>, bool)> {
        let mut vars = json!({"page": page});
        let (mut decl, mut args) = (String::from("$page:Int"), String::from("type:ANIME,isAdult:false"));
        let mut add = |name: &str, ty: &str, arg: &str, v: Value| {
            decl += &format!(",${name}:{ty}");
            args += &format!(",{arg}:${name}");
            vars[name] = v;
        };
        let search = f.search.trim();
        if !search.is_empty() {
            add("q", "String", "search", json!(search));
        }
        if !f.genres.is_empty() {
            add("g", "[String]", "genre_in", json!(f.genres));
        }
        if !f.format.is_empty() {
            add("f", "MediaFormat", "format", json!(f.format));
        }
        if !f.status.is_empty() {
            add("st", "MediaStatus", "status", json!(f.status));
        }
        if !f.season.is_empty() {
            add("se", "MediaSeason", "season", json!(f.season));
        }
        if let Some(y) = f.year {
            add("y", "Int", "seasonYear", json!(y));
        }
        if f.min_score > 0 {
            add("m", "Int", "averageScore_greater", json!(f.min_score * 10 - 1));
        }
        let sort = if !search.is_empty() && f.sort == 0 { "SEARCH_MATCH" } else { SORTS[f.sort].0 };
        let q = format!("query({decl}){{Page(page:$page,perPage:48){{pageInfo{{hasNextPage}} media({args},sort:{sort}){{$F}}}}}}");
        let v = self.graphql(&q, vars, 2 * HOUR)?;
        let mut list = Media::list(&v["Page"]["media"]);
        // L'index d'AniList peut être en retard d'un point sur la note affichée.
        list.retain(|m| m.score.unwrap_or(0) >= f.min_score * 10);
        Ok((list, v["Page"]["pageInfo"]["hasNextPage"] == true))
    }

    pub fn random(&self) -> Res<i64> {
        // Tirage parmi les animés les plus suivis et bien notés.
        let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() / 100) % 1500 + 1;
        let q = format!("{{Page(page:{n},perPage:1){{media(type:ANIME,isAdult:false,averageScore_greater:69,sort:POPULARITY_DESC){{id}}}}}}");
        self.graphql(&q, json!({}), 0)?["Page"]["media"][0]["id"].as_i64().ok_or_else(|| "Aucun animé trouvé.".into())
    }

    pub fn calendar(&self, from: i64) -> Res<Vec<Airing>> {
        let to = from + 7 * DAY as i64;
        let pages: String = (1..=5)
            .map(|p| format!("p{p}:Page(page:{p},perPage:50){{airingSchedules(airingAt_greater:{},airingAt_lesser:{to},sort:TIME){{airingAt episode media{{$F isAdult countryOfOrigin}}}}}} ", from - 1))
            .collect();
        let v = self.graphql(&format!("{{{pages}}}"), json!({}), HOUR)?;
        let mut out: Vec<Airing> = (1..=5)
            .flat_map(|p| v[format!("p{p}")]["airingSchedules"].as_array().cloned().unwrap_or_default())
            .filter(|a| a["media"]["isAdult"] != true)
            .filter_map(|a| Some(Airing { at: a["airingAt"].as_i64()?, episode: a["episode"].as_u64()? as u32, media: Media::parse(&a["media"])? }))
            .collect();
        out.sort_by_key(|a| a.at);
        out.dedup_by_key(|a| (a.at, a.media.id, a.episode));
        Ok(out)
    }

    pub fn detail(&self, id: i64) -> Res<Detail> {
        let q = "query($id:Int){Media(id:$id){$F description(asHtml:false) synonyms source favourites startDate{year month day} endDate{year month day} trailer{id site} tags{name rank isMediaSpoiler} externalLinks{site url type}
            characters(perPage:24,sort:[ROLE,RELEVANCE]){edges{role node{name{full} image{large}} voiceActors(language:JAPANESE){name{full} image{large}}}}
            staff(perPage:10,sort:RELEVANCE){edges{role node{name{full}}}}
            relations{edges{relationType(version:2) node{type $F}}}
            recommendations(perPage:18,sort:RATING_DESC){nodes{mediaRecommendation{$F}}}}}";
        Detail::parse(&self.graphql(q, json!({"id": id}), 6 * HOUR)?["Media"]).ok_or_else(|| "Fiche illisible.".into())
    }

    pub fn mal_info(&self, mal: i64) -> Res<MalInfo> {
        Ok(MalInfo::parse(&self.mal(&format!("anime/{mal}/full"), 6 * HOUR)?["data"]))
    }
    pub fn mal_stats(&self, mal: i64) -> Res<MalStats> {
        Ok(MalStats::parse(&self.mal(&format!("anime/{mal}/statistics"), DAY)?["data"]))
    }
    pub fn mal_episodes(&self, mal: i64, page: u32) -> Res<(Vec<Episode>, bool)> {
        let v = self.mal(&format!("anime/{mal}/episodes?page={page}"), 6 * HOUR)?;
        Ok((episodes(&v["data"]), v["pagination"]["has_next_page"] == true))
    }
    pub fn mal_reviews(&self, mal: i64) -> Res<Vec<Review>> {
        Ok(reviews(&self.mal(&format!("anime/{mal}/reviews"), DAY)?["data"]))
    }

    /// Fiches à jour, par paquets de 50. `field` vaut `id_in` ou `idMal_in`.
    pub fn media_batch(&self, field: &str, ids: &[i64], mut progress: impl FnMut(usize)) -> Res<Vec<Media>> {
        let mut out = Vec::with_capacity(ids.len());
        for (i, chunk) in ids.chunks(50).enumerate() {
            progress(i * 50);
            let q = format!("query($ids:[Int]){{Page(perPage:50){{media(type:ANIME,{field}:$ids){{$F}}}}}}");
            out.extend(Media::list(&self.graphql(&q, json!({"ids": chunk}), 0)?["Page"]["media"]));
        }
        Ok(out)
    }

    pub fn import_anilist(&self, user: &str) -> Res<Vec<Entry>> {
        let q = "query($u:String){MediaListCollection(userName:$u,type:ANIME){lists{isCustomList entries{status score(format:POINT_10_DECIMAL) progress notes startedAt{year month day} completedAt{year month day} updatedAt media{$F}}}}}";
        let v = self.graphql(q, json!({"u": user}), 0).map_err(|e| if e == "Introuvable." { "Ce compte AniList n'existe pas ou sa liste est privée.".into() } else { e })?;
        let date = |d: &Value| match (d["year"].as_i64(), d["month"].as_i64(), d["day"].as_i64()) {
            (Some(y), Some(m), Some(j)) => format!("{y:04}-{m:02}-{j:02}"),
            _ => String::new(),
        };
        let lists = v["MediaListCollection"]["lists"].as_array().cloned().unwrap_or_default();
        Ok(lists
            .iter()
            .flat_map(|l| l["entries"].as_array().cloned().unwrap_or_default())
            .filter_map(|e| {
                let status = match e["status"].as_str()? {
                    "COMPLETED" => Status::Completed,
                    "PAUSED" => Status::Paused,
                    "DROPPED" => Status::Dropped,
                    "PLANNING" => Status::Planning,
                    _ => Status::Watching,
                };
                Some(Entry {
                    media: Media::parse(&e["media"])?,
                    status,
                    score: e["score"].as_f64().unwrap_or(0.0) as f32,
                    progress: e["progress"].as_u64().unwrap_or(0) as u32,
                    favorite: false,
                    notes: s(&e["notes"]),
                    started: date(&e["startedAt"]),
                    finished: date(&e["completedAt"]),
                    updated: e["updatedAt"].as_i64().unwrap_or(0),
                })
            })
            .collect())
    }

    /// Liste publique d'un compte MyAnimeList.
    pub fn mal_list(&self, user: &str) -> Res<Vec<MalEntry>> {
        if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err("Ce pseudo MyAnimeList n'est pas valide.".into());
        }
        let mut out = Vec::new();
        loop {
            let url = format!("https://myanimelist.net/animelist/{user}/load.json?status=7&offset={}", out.len());
            let v = self
                .send(&url, None, &self.mal)
                .map_err(|e| if e.starts_with("Connexion") || e.starts_with("Trop") { e } else { "Liste introuvable : vérifiez le pseudo et que la liste est publique.".into() })?;
            let rows = v.as_array().ok_or("Liste MyAnimeList illisible.")?;
            out.extend(rows.iter().filter_map(|r| {
                Some(MalEntry {
                    id: r["anime_id"].as_i64()?,
                    status: mal_status(r["status"].as_i64().unwrap_or(6)),
                    score: r["score"].as_f64().unwrap_or(0.0) as f32,
                    progress: r["num_watched_episodes"].as_u64().unwrap_or(0) as u32,
                    ..Default::default()
                })
            }));
            if rows.len() < 300 {
                return Ok(out);
            }
        }
    }

    /// Retrouve les fiches AniList d'entrées MyAnimeList. Renvoie aussi le nombre d'introuvables.
    pub fn resolve(&self, list: Vec<MalEntry>, progress: impl FnMut(usize)) -> Res<(Vec<Entry>, usize)> {
        let ids: Vec<i64> = list.iter().map(|e| e.id).collect();
        let found: HashMap<i64, Media> = self.media_batch("idMal_in", &ids, progress)?.into_iter().filter_map(|m| Some((m.mal?, m))).collect();
        let total = list.len();
        let now = chrono::Utc::now().timestamp();
        let out: Vec<Entry> = list
            .into_iter()
            .filter_map(|e| {
                Some(Entry {
                    media: found.get(&e.id)?.clone(),
                    status: e.status,
                    score: e.score,
                    progress: e.progress,
                    favorite: false,
                    notes: e.notes,
                    started: e.started,
                    finished: e.finished,
                    updated: now,
                })
            })
            .collect();
        let missing = total - out.len();
        Ok((out, missing))
    }
}

pub struct MalEntry {
    pub id: i64,
    pub status: Status,
    pub score: f32,
    pub progress: u32,
    pub notes: String,
    pub started: String,
    pub finished: String,
}

impl Default for MalEntry {
    fn default() -> Self {
        MalEntry { id: 0, status: Status::Planning, score: 0.0, progress: 0, notes: String::new(), started: String::new(), finished: String::new() }
    }
}

pub fn mal_status(n: i64) -> Status {
    match n {
        1 => Status::Watching,
        2 => Status::Completed,
        3 => Status::Paused,
        4 => Status::Dropped,
        _ => Status::Planning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_spaces_requests() {
        let l = Limiter::new(2, Duration::from_millis(120));
        let t = Instant::now();
        (0..5).for_each(|_| l.wait());
        assert!(t.elapsed() >= Duration::from_millis(240));
    }

    #[test]
    fn stale_cache_is_used_offline() {
        let dir = std::env::temp_dir().join(format!("anirust-cache-{}", std::process::id()));
        let api = Api::new(dir.clone());
        assert_eq!(api.cached("k", 60, || Ok(json!(1))).unwrap(), 1);
        assert_eq!(api.cached("k", 60, || panic!("la copie récente suffit")).unwrap(), 1);
        assert_eq!(api.cached("k", 0, || Err("hors ligne".into())).unwrap(), 1);
        assert_eq!(api.cached("k", 0, || Ok(json!(2))).unwrap(), 2);
        assert!(api.cached("autre", 0, || Err("hors ligne".into())).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Vérifie les vrais services : `cargo test live -- --ignored`.
#[cfg(test)]
mod live {
    use super::*;

    fn api(name: &str) -> (Api, PathBuf) {
        let dir = std::env::temp_dir().join(format!("anirust-live-{name}-{}", std::process::id()));
        (Api::new(dir.clone()), dir)
    }

    #[test]
    #[ignore = "réseau"]
    fn live_catalogue() {
        let (a, dir) = api("catalogue");
        let h = a.home(false).unwrap();
        assert!(h.trending.len() > 10 && h.season.len() > 10 && h.top.len() > 10 && h.movies.len() > 10);
        let f = Filters { genres: vec!["Action".into()], format: "TV".into(), status: "FINISHED".into(), season: "FALL".into(), year: Some(2023), min_score: 7, sort: 1, ..Default::default() };
        let (list, _) = a.browse(&f, 1).unwrap();
        assert!(!list.is_empty() && list.iter().all(|m| m.score >= Some(70) && m.year == Some(2023) && m.genres.contains(&"Action".to_string())));
        assert!(a.browse(&Filters { search: "frieren".into(), ..Default::default() }, 1).unwrap().0.iter().any(|m| m.mal == Some(52991)));
        assert!(a.random().unwrap() > 0);
        let now = chrono::Utc::now().timestamp();
        let cal = a.calendar(now).unwrap();
        assert!(!cal.is_empty() && cal.iter().all(|x| x.at >= now && x.at <= now + 7 * DAY as i64));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "réseau"]
    fn live_mal_and_import() {
        let (a, dir) = api("mal");
        let i = a.mal_info(52991).unwrap();
        assert!(i.score.unwrap() > 8.0 && !i.openings.is_empty());
        assert!(a.mal_stats(52991).unwrap().votes[9] > 1000);
        assert_eq!(a.mal_episodes(52991, 1).unwrap().0.len(), 28);
        assert!(!a.mal_reviews(52991).unwrap().is_empty());
        let (page, more) = a.mal_episodes(21, 2).unwrap();
        assert!(more && page[0].number > 90);
        let mut list = a.mal_list("Xinil").unwrap();
        assert!(list.len() > 300);
        list.truncate(60);
        let (found, missing) = a.resolve(list, |_| {}).unwrap();
        assert_eq!(found.len() + missing, 60);
        assert!(found.len() > 50);
        assert!(a.mal_list("compte-inexistant-zz9").is_err());
        assert!(a.import_anilist("compte-inexistant-zz9").unwrap_err().contains("n'existe pas"));
        fs::remove_dir_all(dir).unwrap();
    }
}
