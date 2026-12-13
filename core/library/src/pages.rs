//! Composite pages: an artist's page, Home and the column browser.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::{ALBUM_COLUMNS, AlbumRow, Library, Result, TRACK_COLUMNS, TRACK_FROM, TrackRow};
use crate::{album_row, track_row};

/// Release-type sections, in display order.
const SECTIONS: [&str; 7] = [
    "albums",
    "eps",
    "singles",
    "live",
    "compilations",
    "soundtracks",
    "other",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseSection {
    /// albums, eps, singles, live, compilations, soundtracks or other.
    pub kind: String,
    pub albums: Vec<AlbumRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    pub name: String,
    /// The picture the owner chose for the artist, else their most recent release's cover.
    pub art_hash: Option<String>,
    /// Where the chosen picture came from ("online", "cover", "file"); `None` when automatic.
    pub art_source: Option<String>,
    /// Most played songs (played at least once), up to ten.
    pub top_songs: Vec<TrackRow>,
    pub sections: Vec<ReleaseSection>,
    /// Other artists' albums with songs by this artist.
    pub appears_on: Vec<AlbumRow>,
}

/// What Album of the Day starts from: who's been played lately and what the library holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiscoverBasis {
    /// Album artists by plays since the cut-off, most first.
    pub recent: Vec<(String, i64)>,
    /// Album artists by album count, most first.
    pub by_albums: Vec<(String, i64)>,
    /// Every album artist and song artist.
    pub artists: Vec<String>,
    /// (album artist, title) of every album.
    pub albums: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub recently_played: Vec<AlbumRow>,
    pub recently_added: Vec<AlbumRow>,
    pub most_played: Vec<AlbumRow>,
}

/// The section for a MusicBrainz release type ("album", "ep", "album; live", "Album/Soundtrack"…).
/// Secondary types (live, compilation, soundtrack) win over the primary one.
pub(crate) fn section(release_type: Option<&str>, compilation: bool) -> &'static str {
    let t = release_type.unwrap_or("").to_lowercase();
    let has = |w: &str| {
        t.split(|c: char| !c.is_alphanumeric())
            .any(|part| part == w)
    };
    if has("live") {
        "live"
    } else if has("soundtrack") {
        "soundtracks"
    } else if has("compilation") || (compilation && t.is_empty()) {
        "compilations"
    } else if has("ep") {
        "eps"
    } else if has("single") {
        "singles"
    } else if t.is_empty() || has("album") {
        "albums"
    } else {
        "other"
    }
}

fn albums(c: &Connection, sql: &str, p: impl rusqlite::Params) -> Result<Vec<AlbumRow>> {
    let mut s = c.prepare_cached(sql)?;
    let rows = s.query_map(p, album_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

impl Library {
    pub fn artist_page(&self, name: &str) -> Result<ArtistPage> {
        let name = name.to_owned();
        self.db.read(move |c| {
            let mut s = c.prepare_cached(&format!(
                "SELECT {ALBUM_COLUMNS},
                    (SELECT g.value FROM tracks t JOIN tags g ON g.track_id = t.id
                     WHERE t.album_id = a.id AND g.field = 'releasetype' LIMIT 1)
                 FROM albums a WHERE a.albumartist = ? COLLATE NOCASE
                 ORDER BY a.year DESC, a.sort_title"
            ))?;
            let own: Vec<(AlbumRow, Option<String>)> = s
                .query_map([&name], |r| Ok((album_row(r)?, r.get(11)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let chosen: Option<(String, String)> = c
                .query_row(
                    "SELECT art_hash, source FROM artist_art WHERE name = ?",
                    [&name],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (art_hash, art_source) = match chosen {
                Some((hash, source)) => (Some(hash), Some(source)),
                None => (own.iter().find_map(|(a, _)| a.art_hash.clone()), None),
            };
            let sections = SECTIONS
                .iter()
                .map(|kind| ReleaseSection {
                    kind: (*kind).to_owned(),
                    albums: own
                        .iter()
                        .filter(|(a, t)| section(t.as_deref(), a.compilation) == *kind)
                        .map(|(a, _)| a.clone())
                        .collect(),
                })
                .filter(|s| !s.albums.is_empty())
                .collect();
            let mut s = c.prepare_cached(&format!(
                "SELECT {TRACK_COLUMNS} FROM {TRACK_FROM}
                 WHERE t.missing_since IS NULL AND u.play_count > 0
                   AND (t.albumartist = ?1 COLLATE NOCASE OR t.id IN
                        (SELECT track_id FROM tags WHERE field = 'artist' AND value = ?1 COLLATE NOCASE))
                 ORDER BY u.play_count DESC, u.last_played DESC LIMIT 10"
            ))?;
            let top_songs = s
                .query_map([&name], track_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let appears_on = albums(
                c,
                &format!(
                    "SELECT {ALBUM_COLUMNS} FROM albums a WHERE a.albumartist <> ?1 COLLATE NOCASE
                       AND a.id IN (SELECT t.album_id FROM tracks t JOIN tags g ON g.track_id = t.id
                                    WHERE g.field = 'artist' AND g.value = ?1 COLLATE NOCASE
                                      AND t.missing_since IS NULL)
                     ORDER BY a.year DESC, a.sort_title"
                ),
                [&name],
            )?;
            Ok(ArtistPage {
                name,
                art_hash,
                art_source,
                top_songs,
                sections,
                appears_on,
            })
        })
    }

    /// Uses `hash` (already in the artwork cache) as these artists' picture.
    pub fn set_artist_art(&self, names: &[String], hash: &str, source: &str) -> Result<()> {
        let names = names.to_vec();
        let (hash, source) = (hash.to_owned(), source.to_owned());
        let at = crate::db::now();
        self.db.write(move |tx| {
            let mut s = tx.prepare_cached(
                "INSERT INTO artist_art(name, art_hash, source, set_at) VALUES (?, ?, ?, ?)
                 ON CONFLICT(name) DO UPDATE SET art_hash = excluded.art_hash,
                    source = excluded.source, set_at = excluded.set_at",
            )?;
            for n in &names {
                s.execute(params![n, hash, source, at])?;
            }
            Ok(())
        })
    }

    /// See [`DiscoverBasis`]; `since` in seconds since 1970.
    pub fn discover_basis(&self, since: i64) -> Result<DiscoverBasis> {
        self.db.read(move |c| {
            let pairs = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<Vec<(String, i64)>> {
                let mut s = c.prepare(sql)?;
                let rows = s.query_map(p, |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            };
            let recent = pairs(
                "SELECT t.albumartist, COUNT(*) n FROM play_events e JOIN tracks t ON t.uid = e.track_uid
                 WHERE e.at >= ? AND t.albumartist <> '' AND t.compilation = 0
                 GROUP BY t.albumartist COLLATE NOCASE ORDER BY n DESC LIMIT 40",
                &[&since],
            )?;
            let by_albums = pairs(
                "SELECT albumartist, COUNT(*) n FROM albums WHERE albumartist <> '' AND compilation = 0
                 GROUP BY albumartist COLLATE NOCASE ORDER BY n DESC LIMIT 200",
                &[],
            )?;
            let mut s = c.prepare(
                "SELECT albumartist FROM albums UNION SELECT value FROM tags WHERE field = 'artist'",
            )?;
            let artists = s
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            let mut s = c.prepare("SELECT albumartist, title FROM albums")?;
            let albums = s
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
            Ok(DiscoverBasis { recent, by_albums, artists, albums })
        })
    }

    /// Back to showing these artists' latest cover.
    pub fn clear_artist_art(&self, names: &[String]) -> Result<()> {
        let names = names.to_vec();
        self.db.write(move |tx| {
            let mut s = tx.prepare_cached("DELETE FROM artist_art WHERE name = ?")?;
            for n in &names {
                s.execute([n])?;
            }
            Ok(())
        })
    }

    pub fn home(&self) -> Result<Home> {
        self.db.read(|c| {
            let per_album = |measure: &str, filter: &str| {
                format!(
                    "SELECT {ALBUM_COLUMNS} FROM albums a JOIN (
                        SELECT t.album_id, {measure} AS m FROM tracks t JOIN user_data u ON u.track_uid = t.uid
                        WHERE {filter} AND t.missing_since IS NULL GROUP BY t.album_id
                     ) p ON p.album_id = a.id ORDER BY p.m DESC LIMIT ?"
                )
            };
            Ok(Home {
                recently_played: albums(
                    c,
                    &per_album("MAX(u.last_played)", "u.last_played IS NOT NULL"),
                    params![12],
                )?,
                recently_added: albums(
                    c,
                    &format!("SELECT {ALBUM_COLUMNS} FROM albums a ORDER BY a.added_at DESC, a.id DESC LIMIT ?"),
                    params![12],
                )?,
                most_played: albums(
                    c,
                    &per_album("SUM(u.play_count)", "u.play_count > 0"),
                    params![12],
                )?,
            })
        })
    }
}

/// A name in a column browser column, with how many albums it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseItem {
    /// Empty for albums without a genre.
    pub name: String,
    pub album_count: i64,
}

/// The column browser: genres; album artists in the chosen genre; albums by the chosen artist
/// in the chosen genre. `None` in a filter means all.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Browse {
    pub genres: Vec<BrowseItem>,
    pub artists: Vec<BrowseItem>,
    pub albums: Vec<AlbumRow>,
}

impl Library {
    pub fn browse(&self, genre: Option<&str>, artist: Option<&str>) -> Result<Browse> {
        let (genre, artist) = (genre.map(str::to_owned), artist.map(str::to_owned));
        self.db.read(move |c| {
            let items = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<Vec<BrowseItem>> {
                let mut s = c.prepare_cached(sql)?;
                let rows = s.query_map(p, |r| {
                    Ok(BrowseItem {
                        name: r.get(0)?,
                        album_count: r.get(1)?,
                    })
                })?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            };
            let genres = items(
                "SELECT COALESCE(genre, ''), COUNT(*) FROM albums GROUP BY COALESCE(genre, '') COLLATE NOCASE
                 ORDER BY COALESCE(genre, '') = '', COALESCE(genre, '') COLLATE NOCASE",
                &[],
            )?;
            let artists = items(
                "SELECT albumartist, COUNT(*) FROM albums
                 WHERE ?1 IS NULL OR COALESCE(genre, '') = ?1 COLLATE NOCASE
                 GROUP BY albumartist COLLATE NOCASE ORDER BY MIN(sort_artist)",
                &[&genre],
            )?;
            let mut s = c.prepare_cached(&format!(
                "SELECT {ALBUM_COLUMNS} FROM albums a
                 WHERE (?1 IS NULL OR COALESCE(a.genre, '') = ?1 COLLATE NOCASE)
                   AND (?2 IS NULL OR a.albumartist = ?2 COLLATE NOCASE)
                 ORDER BY a.sort_artist, a.year, a.sort_title"
            ))?;
            let albums = s
                .query_map(params![genre, artist], album_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Browse {
                genres,
                artists,
                albums,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::section;

    #[test]
    fn release_types_map_to_sections() {
        assert_eq!(section(Some("album"), false), "albums");
        assert_eq!(section(None, false), "albums");
        assert_eq!(section(None, true), "compilations");
        assert_eq!(section(Some("EP"), false), "eps");
        assert_eq!(section(Some("single"), false), "singles");
        assert_eq!(section(Some("album; live"), false), "live");
        assert_eq!(section(Some("Album/Soundtrack"), false), "soundtracks");
        assert_eq!(section(Some("album; compilation"), false), "compilations");
        assert_eq!(section(Some("broadcast"), false), "other");
    }
}
