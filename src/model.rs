//! Types affichés par l'application et lecture des réponses AniList / MyAnimeList.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Champs demandés à AniList pour une carte d'animé.
pub const MEDIA_FIELDS: &str = "id idMal title{romaji english native} coverImage{extraLarge} bannerImage averageScore popularity episodes duration format status season seasonYear genres studios(isMain:true){nodes{name}} nextAiringEpisode{episode airingAt}";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Media {
    pub id: i64,
    pub mal: Option<i64>,
    pub romaji: String,
    pub english: String,
    pub native: String,
    pub cover: String,
    pub banner: String,
    pub score: Option<u32>,
    pub popularity: u64,
    pub episodes: Option<u32>,
    pub duration: Option<u32>,
    pub format: String,
    pub status: String,
    pub season: String,
    pub year: Option<i32>,
    pub genres: Vec<String>,
    pub studio: String,
    /// (numéro, horodatage Unix) du prochain épisode.
    pub next: Option<(u32, i64)>,
    #[serde(skip)]
    pub description: String,
}

pub fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

impl Media {
    pub fn parse(v: &Value) -> Option<Media> {
        Some(Media {
            id: v["id"].as_i64()?,
            mal: v["idMal"].as_i64(),
            romaji: s(&v["title"]["romaji"]),
            english: s(&v["title"]["english"]),
            native: s(&v["title"]["native"]),
            cover: s(&v["coverImage"]["extraLarge"]),
            banner: s(&v["bannerImage"]),
            score: v["averageScore"].as_u64().map(|n| n as u32),
            popularity: v["popularity"].as_u64().unwrap_or(0),
            episodes: v["episodes"].as_u64().map(|n| n as u32),
            duration: v["duration"].as_u64().map(|n| n as u32),
            format: s(&v["format"]),
            status: s(&v["status"]),
            season: s(&v["season"]),
            year: v["seasonYear"].as_i64().map(|n| n as i32),
            genres: arr(&v["genres"]).iter().map(s).collect(),
            studio: s(&v["studios"]["nodes"][0]["name"]),
            next: v["nextAiringEpisode"]["episode"]
                .as_u64()
                .zip(v["nextAiringEpisode"]["airingAt"].as_i64())
                .map(|(e, t)| (e as u32, t)),
            description: strip_html(v["description"].as_str().unwrap_or_default()),
        })
    }

    pub fn list(v: &Value) -> Vec<Media> {
        arr(v).iter().filter_map(Media::parse).collect()
    }

    pub fn title(&self, english: bool) -> &str {
        let (first, second) = if english { (&self.english, &self.romaji) } else { (&self.romaji, &self.english) };
        [first, second, &self.native].into_iter().find(|t| !t.is_empty()).map_or("Sans titre", |t| t)
    }

    /// Nombre d'épisodes déjà diffusés, s'il est connu.
    pub fn aired(&self, now: i64) -> Option<u32> {
        match (self.status.as_str(), self.next) {
            ("NOT_YET_RELEASED", _) => Some(0),
            (_, Some((ep, at))) => Some(if at <= now { ep } else { ep.saturating_sub(1) }),
            ("FINISHED", None) => self.episodes,
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct Person {
    pub name: String,
    pub role: String,
    pub image: String,
    pub voice: String,
    pub voice_image: String,
}

#[derive(Clone, Default)]
pub struct Detail {
    pub media: Media,
    pub synonyms: Vec<String>,
    pub source: String,
    pub dates: String,
    pub trailer: Option<String>,
    pub tags: Vec<(String, u32)>,
    pub links: Vec<(String, String, bool)>,
    pub cast: Vec<Person>,
    pub staff: Vec<(String, String)>,
    pub relations: Vec<(String, Media)>,
    pub recommendations: Vec<Media>,
    pub favourites: u64,
}

impl Detail {
    pub fn parse(v: &Value) -> Option<Detail> {
        let date = |d: &Value| {
            let y = d["year"].as_i64()?;
            Some(match (d["month"].as_i64(), d["day"].as_i64()) {
                (Some(m), Some(j)) => format!("{j:02}/{m:02}/{y}"),
                (Some(m), None) => format!("{m:02}/{y}"),
                _ => y.to_string(),
            })
        };
        let dates = match (date(&v["startDate"]), date(&v["endDate"])) {
            (Some(a), Some(b)) if a == b => a,
            (Some(a), Some(b)) => format!("{a} – {b}"),
            (Some(a), None) => format!("Depuis le {a}"),
            _ => String::new(),
        };
        let id = s(&v["trailer"]["id"]);
        let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        let trailer = match v["trailer"]["site"].as_str() {
            Some("youtube") if plain => Some(format!("https://www.youtube.com/watch?v={id}")),
            Some("dailymotion") if plain => Some(format!("https://www.dailymotion.com/video/{id}")),
            _ => None,
        };
        Some(Detail {
            media: Media::parse(v)?,
            synonyms: arr(&v["synonyms"]).iter().map(s).collect(),
            source: s(&v["source"]),
            dates,
            trailer,
            tags: arr(&v["tags"])
                .iter()
                .filter(|t| t["isMediaSpoiler"] != true)
                .map(|t| (s(&t["name"]), t["rank"].as_u64().unwrap_or(0) as u32))
                .take(14)
                .collect(),
            links: arr(&v["externalLinks"])
                .iter()
                .map(|l| (s(&l["site"]), s(&l["url"]), l["type"] == "STREAMING"))
                .filter(|l| l.1.starts_with("https://") || l.1.starts_with("http://"))
                .collect(),
            cast: arr(&v["characters"]["edges"])
                .iter()
                .map(|e| Person {
                    name: s(&e["node"]["name"]["full"]),
                    image: s(&e["node"]["image"]["large"]),
                    role: match e["role"].as_str() {
                        Some("MAIN") => "Principal",
                        Some("SUPPORTING") => "Secondaire",
                        _ => "Figurant",
                    }
                    .into(),
                    voice: s(&e["voiceActors"][0]["name"]["full"]),
                    voice_image: s(&e["voiceActors"][0]["image"]["large"]),
                })
                .collect(),
            staff: arr(&v["staff"]["edges"]).iter().map(|e| (s(&e["node"]["name"]["full"]), s(&e["role"]))).collect(),
            relations: arr(&v["relations"]["edges"])
                .iter()
                .filter(|e| e["node"]["type"] == "ANIME")
                .filter_map(|e| Some((relation(e["relationType"].as_str()?).to_owned(), Media::parse(&e["node"])?)))
                .collect(),
            recommendations: arr(&v["recommendations"]["nodes"])
                .iter()
                .filter_map(|n| Media::parse(&n["mediaRecommendation"]))
                .collect(),
            favourites: v["favourites"].as_u64().unwrap_or(0),
        })
    }
}

#[derive(Clone, Default)]
pub struct MalInfo {
    pub score: Option<f64>,
    pub voters: u64,
    pub rank: Option<u64>,
    pub popularity: Option<u64>,
    pub members: u64,
    pub rating: String,
    pub background: String,
    pub openings: Vec<String>,
    pub endings: Vec<String>,
}

impl MalInfo {
    pub fn parse(v: &Value) -> MalInfo {
        MalInfo {
            score: v["score"].as_f64().filter(|n| *n > 0.0),
            voters: v["scored_by"].as_u64().unwrap_or(0),
            rank: v["rank"].as_u64().filter(|n| *n > 0),
            popularity: v["popularity"].as_u64(),
            members: v["members"].as_u64().unwrap_or(0),
            rating: s(&v["rating"]),
            background: s(&v["background"]),
            openings: arr(&v["theme"]["openings"]).iter().map(s).collect(),
            endings: arr(&v["theme"]["endings"]).iter().map(s).collect(),
        }
    }
}

#[derive(Clone, Default)]
pub struct MalStats {
    pub votes: [u64; 10],
    /// En cours, terminé, en pause, abandonné, prévu.
    pub viewers: [u64; 5],
}

impl MalStats {
    pub fn parse(v: &Value) -> MalStats {
        let mut out = MalStats::default();
        for e in arr(&v["scores"]) {
            if let Some(n @ 1..=10) = e["score"].as_u64() {
                out.votes[n as usize - 1] = e["votes"].as_u64().unwrap_or(0);
            }
        }
        for (slot, key) in out.viewers.iter_mut().zip(["watching", "completed", "on_hold", "dropped", "plan_to_watch"]) {
            *slot = v[key].as_u64().unwrap_or(0);
        }
        out
    }
}

#[derive(Clone)]
pub struct Episode {
    pub number: u32,
    pub title: String,
    pub aired: String,
    pub score: Option<f64>,
    pub filler: bool,
    pub recap: bool,
}

pub fn episodes(v: &Value) -> Vec<Episode> {
    arr(v)
        .iter()
        .filter_map(|e| {
            Some(Episode {
                number: e["mal_id"].as_u64()? as u32,
                title: s(&e["title"]),
                aired: e["aired"]
                    .as_str()
                    .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                    .map(|d| d.format("%d/%m/%Y").to_string())
                    .unwrap_or_default(),
                score: e["score"].as_f64().filter(|n| *n > 0.0),
                filler: e["filler"] == true,
                recap: e["recap"] == true,
            })
        })
        .collect()
}

#[derive(Clone)]
pub struct Review {
    pub user: String,
    pub score: u64,
    pub date: String,
    pub text: String,
    pub spoiler: bool,
    pub url: String,
}

pub fn reviews(v: &Value) -> Vec<Review> {
    arr(v)
        .iter()
        .map(|r| Review {
            user: s(&r["user"]["username"]),
            score: r["score"].as_u64().unwrap_or(0),
            date: r["date"].as_str().unwrap_or_default().chars().take(10).collect(),
            text: s(&r["review"]),
            spoiler: r["is_spoiler"] == true,
            url: s(&r["url"]),
        })
        .collect()
}

#[derive(Clone)]
pub struct Airing {
    pub at: i64,
    pub episode: u32,
    pub media: Media,
}

pub fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        if rest[open..open + close].to_ascii_lowercase().starts_with("<br") {
            out.push('\n');
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    for (from, to) in [("&quot;", "\""), ("&#039;", "'"), ("&rsquo;", "’"), ("&mdash;", "—"), ("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&"), ("\r", ""), ("~!", ""), ("!~", "")] {
        out = out.replace(from, to);
    }
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().to_owned()
}

pub const GENRES: [(&str, &str); 18] = [
    ("Action", "Action"),
    ("Adventure", "Aventure"),
    ("Comedy", "Comédie"),
    ("Drama", "Drame"),
    ("Ecchi", "Ecchi"),
    ("Fantasy", "Fantastique"),
    ("Horror", "Horreur"),
    ("Mahou Shoujo", "Magical girl"),
    ("Mecha", "Mecha"),
    ("Music", "Musique"),
    ("Mystery", "Mystère"),
    ("Psychological", "Psychologique"),
    ("Romance", "Romance"),
    ("Sci-Fi", "Science-fiction"),
    ("Slice of Life", "Tranche de vie"),
    ("Sports", "Sport"),
    ("Supernatural", "Surnaturel"),
    ("Thriller", "Thriller"),
];
pub const FORMATS: [(&str, &str); 7] = [
    ("TV", "Série TV"),
    ("TV_SHORT", "Série courte"),
    ("MOVIE", "Film"),
    ("OVA", "OVA"),
    ("ONA", "ONA"),
    ("SPECIAL", "Spécial"),
    ("MUSIC", "Clip"),
];
pub const STATES: [(&str, &str); 5] = [
    ("RELEASING", "En diffusion"),
    ("FINISHED", "Terminé"),
    ("NOT_YET_RELEASED", "À venir"),
    ("HIATUS", "En pause"),
    ("CANCELLED", "Annulé"),
];
pub const SEASONS: [(&str, &str); 4] = [("WINTER", "Hiver"), ("SPRING", "Printemps"), ("SUMMER", "Été"), ("FALL", "Automne")];
const SOURCES: [(&str, &str); 9] = [
    ("MANGA", "Manga"),
    ("LIGHT_NOVEL", "Light novel"),
    ("ORIGINAL", "Œuvre originale"),
    ("VIDEO_GAME", "Jeu vidéo"),
    ("VISUAL_NOVEL", "Visual novel"),
    ("NOVEL", "Roman"),
    ("WEB_NOVEL", "Web novel"),
    ("GAME", "Jeu"),
    ("OTHER", "Autre"),
];

fn lookup<'a>(table: &[(&'a str, &'a str)], key: &'a str) -> &'a str {
    table.iter().find(|(k, _)| *k == key).map_or(key, |(_, v)| v)
}
pub fn genre(k: &str) -> &str {
    lookup(&GENRES, k)
}
pub fn format_name(k: &str) -> &str {
    lookup(&FORMATS, k)
}
pub fn state_name(k: &str) -> &str {
    lookup(&STATES, k)
}
pub fn season_name(k: &str) -> &str {
    lookup(&SEASONS, k)
}
pub fn source_name(k: &str) -> &str {
    lookup(&SOURCES, k)
}
fn relation(k: &str) -> &str {
    lookup(
        &[
            ("PREQUEL", "Précédent"),
            ("SEQUEL", "Suite"),
            ("PARENT", "Œuvre principale"),
            ("SIDE_STORY", "Histoire parallèle"),
            ("SPIN_OFF", "Spin-off"),
            ("SUMMARY", "Résumé"),
            ("ALTERNATIVE", "Version alternative"),
            ("CHARACTER", "Personnage commun"),
            ("OTHER", "Autre"),
        ],
        k,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_is_removed() {
        assert_eq!(strip_html("A<br><br>\n\n<i>B</i> &amp; C"), "A\n\nB & C");
        assert_eq!(strip_html("1 < 2"), "1 < 2");
    }

    #[test]
    fn aired_follows_the_next_episode() {
        let mut m = Media { status: "RELEASING".into(), next: Some((5, 100)), ..Default::default() };
        assert_eq!(m.aired(99), Some(4));
        assert_eq!(m.aired(100), Some(5));
        m.next = None;
        assert_eq!(m.aired(0), None);
    }
}
