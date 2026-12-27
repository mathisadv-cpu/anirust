//! Import et export au format XML de MyAnimeList.
use crate::{
    api::{MalEntry, Res},
    store::{Entry, Status},
};
use std::io::Read;

pub fn read_xml(bytes: &[u8]) -> Res<Vec<MalEntry>> {
    let mut text = String::new();
    // Le site fournit un .xml.gz ; 64 Mio suffisent très largement à une liste.
    let read = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes).take(64 << 20).read_to_string(&mut text)
    } else {
        bytes.take(64 << 20).read_to_string(&mut text)
    };
    read.map_err(|_| "Fichier illisible.")?;
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).map_err(|_| "Ce fichier n'est pas un export MyAnimeList valide.")?;
    let list: Vec<MalEntry> = doc
        .descendants()
        .filter(|n| n.has_tag_name("anime"))
        .filter_map(|n| {
            let get = |tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap_or("").trim();
            let date = |tag: &str| Some(get(tag)).filter(|d| d.len() == 10 && !d.contains("-00") && !d.starts_with("0000")).unwrap_or("").to_owned();
            Some(MalEntry {
                id: get("series_animedb_id").parse().ok()?,
                status: match get("my_status") {
                    "Watching" | "1" => Status::Watching,
                    "Completed" | "2" => Status::Completed,
                    "On-Hold" | "3" => Status::Paused,
                    "Dropped" | "4" => Status::Dropped,
                    _ => Status::Planning,
                },
                score: get("my_score").parse().unwrap_or(0.0),
                progress: get("my_watched_episodes").parse().unwrap_or(0),
                notes: get("my_comments").to_owned(),
                started: date("my_start_date"),
                finished: date("my_finish_date"),
            })
        })
        .collect();
    if list.is_empty() { Err("Aucun animé dans ce fichier.".into()) } else { Ok(list) }
}

/// Renvoie le XML et le nombre d'animés sans équivalent MyAnimeList, donc non exportés.
pub fn write_xml<'a>(entries: impl Iterator<Item = &'a Entry>) -> (String, usize) {
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let date = |d: &str| if d.is_empty() { "0000-00-00".to_owned() } else { d.to_owned() };
    let (mut out, mut skipped) = (String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<myanimelist>\n<myinfo><user_export_type>1</user_export_type></myinfo>\n"), 0);
    for e in entries {
        let Some(id) = e.media.mal else {
            skipped += 1;
            continue;
        };
        let status = match e.status {
            Status::Watching => "Watching",
            Status::Completed => "Completed",
            Status::Paused => "On-Hold",
            Status::Dropped => "Dropped",
            Status::Planning => "Plan to Watch",
        };
        out += &format!(
            "<anime><series_animedb_id>{id}</series_animedb_id><series_title>{}</series_title><series_episodes>{}</series_episodes><my_watched_episodes>{}</my_watched_episodes><my_start_date>{}</my_start_date><my_finish_date>{}</my_finish_date><my_score>{}</my_score><my_status>{status}</my_status><my_comments>{}</my_comments><update_on_import>1</update_on_import></anime>\n",
            esc(&e.media.romaji),
            e.media.episodes.unwrap_or(0),
            e.progress,
            date(&e.started),
            date(&e.finished),
            e.score.round() as u32,
            esc(&e.notes),
        );
    }
    (out + "</myanimelist>\n", skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Media;
    use std::io::Write;

    #[test]
    fn round_trip() {
        let media = Media { id: 7, mal: Some(52991), romaji: "A & <B>".into(), episodes: Some(28), ..Default::default() };
        let mut e = Entry::new(media, Status::Completed);
        e.score = 9.0;
        e.notes = "Très <bien> & beau".into();
        let orphan = Entry::new(Media { id: 8, ..Default::default() }, Status::Paused);
        let (xml, skipped) = write_xml([&e, &orphan].into_iter());
        assert_eq!(skipped, 1);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        gz.write_all(xml.as_bytes()).unwrap();
        for bytes in [xml.into_bytes(), gz.finish().unwrap()] {
            let back = read_xml(&bytes).unwrap();
            assert_eq!(back.len(), 1);
            assert_eq!((back[0].id, back[0].progress, back[0].score, back[0].status), (52991, 28, 9.0, Status::Completed));
            assert_eq!((back[0].notes.as_str(), &back[0].finished), ("Très <bien> & beau", &e.finished));
        }
        assert!(read_xml(b"pas du xml").is_err());
    }
}
