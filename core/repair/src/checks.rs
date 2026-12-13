//! The deterministic checks: no network, every proposed value taken from the files themselves.
//!
//! Confidence: **high** only where the fix follows from the files with nothing to weigh (the
//! title says "03 - " and the track number is 3); **medium** where it's the likely reading
//! (the majority spelling); **low** for flags with no change.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::genre;
use crate::model::{Album, Change, Check, Confidence, Finding, Source, Track};
use crate::style::Style;
use crate::text;

/// Text fields checked for broken encoding.
const TEXT_FIELDS: &[&str] = &[
    "title",
    "artist",
    "album",
    "albumartist",
    "composer",
    "genre",
    "label",
    "discsubtitle",
    "conductor",
];

fn change(t: &Track, field: &str, after: Vec<String>) -> Change {
    Change {
        track_id: t.id,
        field: field.to_owned(),
        before: t.values(field),
        after,
    }
}

fn finding(
    album: &Album,
    check: Check,
    confidence: Confidence,
    source: Source,
    reason: String,
    changes: Vec<Change>,
) -> Finding {
    let mut tracks: Vec<i64> = changes.iter().map(|c| c.track_id).collect();
    tracks.dedup();
    if tracks.is_empty() {
        tracks = album.tracks.iter().map(|t| t.id).collect();
    }
    Finding {
        album_id: album.id,
        check,
        confidence,
        source,
        reason,
        changes,
        tracks,
    }
}

fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<(&'a str, usize, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total = 0;
    for v in values {
        *counts.entry(v).or_default() += 1;
        total += 1;
    }
    let (v, n) = counts
        .into_iter()
        .max_by_key(|(v, n)| (*n, std::cmp::Reverse(*v)))?;
    Some((v, n, total))
}

type AlbumCheck = fn(&Album, &Style, &mut Vec<Finding>);

/// Per album, then across the library. Checks run in turn on a working copy, each seeing the
/// fixes before it (a title fixed for its encoding, then for its track number), and every
/// change's `before` is what the file holds now.
pub fn scan(albums: &[Album], style: &Style) -> Vec<Finding> {
    const PER_ALBUM: &[AlbumCheck] = &[
        mojibake,
        spaces,
        title_numbers,
        version_info,
        works,
        years,
        sort_names,
        album_artist,
        compilation,
        track_numbers,
        release_ids,
        genres,
        artwork,
    ];
    let mut out = Vec::new();
    let mut work = albums.to_vec();
    for a in &mut work {
        for check in PER_ALBUM {
            let from = out.len();
            check(a, style, &mut out);
            apply(std::slice::from_mut(a), &out[from..]);
        }
    }
    let from = out.len();
    artist_variants(&work, style, &mut out);
    apply(&mut work, &out[from..]);
    if style.full_composer_names {
        let from = out.len();
        composer_variants(&work, &mut out);
        apply(&mut work, &out[from..]);
    }
    let from = out.len();
    soundtracks(&work, style, &mut out);
    apply(&mut work, &out[from..]);
    if style.join_split_albums {
        split_albums(&work, &mut out);
    }
    // `before` is the file's value, not an earlier step's.
    let original: HashMap<i64, &Track> = albums
        .iter()
        .flat_map(|a| a.tracks.iter())
        .map(|t| (t.id, t))
        .collect();
    for f in &mut out {
        for c in &mut f.changes {
            if let Some(t) = original.get(&c.track_id) {
                c.before = t.values(&c.field);
            }
        }
        f.changes.retain(|c| c.before != c.after);
    }
    out
}

/// Applies findings' changes to working copies of albums.
fn apply(albums: &mut [Album], findings: &[Finding]) {
    for f in findings {
        for c in &f.changes {
            for a in albums.iter_mut() {
                if let Some(t) = a.tracks.iter_mut().find(|t| t.id == c.track_id) {
                    t.fields.insert(c.field.clone(), c.after.clone());
                }
            }
        }
    }
}

fn mojibake(a: &Album, _style: &Style, out: &mut Vec<Finding>) {
    let mut changes = Vec::new();
    for t in &a.tracks {
        for f in TEXT_FIELDS {
            let vals = t.values(f);
            let fixed: Vec<Option<String>> = vals.iter().map(|v| text::fix_mojibake(v)).collect();
            if fixed.iter().any(Option::is_some) {
                let after = vals
                    .iter()
                    .zip(fixed)
                    .map(|(v, f)| f.unwrap_or_else(|| v.clone()))
                    .collect();
                changes.push(change(t, f, after));
            }
        }
    }
    if !changes.is_empty() {
        let example = &changes[0];
        let reason = format!(
            "“{}” is UTF-8 read as Latin-1; it reads “{}”",
            example.before.first().cloned().unwrap_or_default(),
            example.after.first().cloned().unwrap_or_default()
        );
        out.push(finding(
            a,
            Check::Mojibake,
            Confidence::High,
            Source::Encoding,
            reason,
            changes,
        ));
    }
}

fn spaces(a: &Album, _style: &Style, out: &mut Vec<Finding>) {
    let mut changes = Vec::new();
    for t in &a.tracks {
        for f in TEXT_FIELDS {
            let vals = t.values(f);
            if vals.iter().any(|v| text::fix_spaces(v).is_some()) {
                let after = vals
                    .iter()
                    .map(|v| text::fix_spaces(v).unwrap_or_else(|| v.clone()))
                    .collect();
                changes.push(change(t, f, after));
            }
        }
    }
    if !changes.is_empty() {
        out.push(finding(
            a,
            Check::TextCleanup,
            Confidence::High,
            Source::Tag {
                field: changes[0].field.clone(),
            },
            "Extra spaces at the start, end or between words".to_owned(),
            changes,
        ));
    }
}

fn title_numbers(a: &Album, _style: &Style, out: &mut Vec<Finding>) {
    let mut sure = Vec::new();
    let mut likely = Vec::new();
    for t in &a.tracks {
        let Some(title) = t.get("title") else {
            continue;
        };
        let Some((n, rest)) = text::leading_number(title) else {
            continue;
        };
        let tag = t.get("tracknumber").and_then(text::parse_number);
        match tag {
            Some((tn, _)) if tn == n => sure.push(change(t, "title", vec![rest.to_owned()])),
            None if text::file_number(&t.file_name).is_some_and(|(_, f)| f == n) => {
                likely.push(change(t, "title", vec![rest.to_owned()]));
                likely.push(change(t, "tracknumber", vec![n.to_string()]));
            }
            _ => {}
        }
    }
    if !sure.is_empty() {
        out.push(finding(
            a,
            Check::TitleTrackNumber,
            Confidence::High,
            Source::Tag {
                field: "tracknumber".into(),
            },
            "Titles start with their own track number".into(),
            sure,
        ));
    }
    if !likely.is_empty() {
        out.push(finding(
            a,
            Check::TitleTrackNumber,
            Confidence::Medium,
            Source::FileName,
            "Titles start with a number the file name also starts with; no track number tag".into(),
            likely,
        ));
    }
}

fn version_info(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    let mut changes = Vec::new();
    for t in &a.tracks {
        let Some(title) = t.get("title") else {
            continue;
        };
        let subtitle = t.get("subtitle").map(str::to_owned);
        let split = text::split_version(title);
        if style.version_in_title {
            if let Some(sub) =
                subtitle.filter(|s| text::is_version(s) && !title.contains(s.as_str()))
            {
                // From its own field into the title.
                changes.push(change(t, "title", vec![format!("{title} ({sub})")]));
                changes.push(change(t, "subtitle", vec![]));
            } else if let Some((base, v)) = split.filter(|_| !title.ends_with([')', ']'])) {
                // "Song - Live" → "Song (Live)".
                changes.push(change(
                    t,
                    "title",
                    vec![format!("{base} ({})", v.join(", "))],
                ));
            }
        } else if let Some((base, v)) = split {
            let v = v.join(", ");
            if subtitle.as_deref().is_some_and(|s| s != v) {
                continue; // Something else is there already; leave both.
            }
            changes.push(change(t, "title", vec![base]));
            changes.push(change(t, "subtitle", vec![v]));
        }
    }
    if !changes.is_empty() {
        let reason = if style.version_in_title {
            "Your style guide puts version info in the title, in brackets"
        } else {
            "Your style guide puts version info (remaster, live, demo…) in its own field"
        };
        out.push(finding(
            a,
            Check::VersionInfo,
            Confidence::Medium,
            Source::StyleGuide,
            reason.to_owned(),
            changes,
        ));
    }
}

/// Classical titles "Work: I. Movement": the work and movement into their own fields, and the
/// title as the style guide wants it. Only where two or more songs on the album share a work,
/// so a pop song with a colon and a number isn't taken for a movement.
fn works(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    if !style.classical_works {
        return;
    }
    let parts: Vec<_> = a
        .tracks
        .iter()
        .map(|t| t.get("title").and_then(text::split_movement))
        .collect();
    let mut per_work: BTreeMap<&str, usize> = BTreeMap::new();
    for (w, ..) in parts.iter().flatten() {
        *per_work.entry(w.as_str()).or_default() += 1;
    }
    let mut changes = Vec::new();
    for (t, p) in a.tracks.iter().zip(&parts) {
        let Some((work, n, name, movement)) = p else {
            continue;
        };
        if per_work.get(work.as_str()).copied().unwrap_or(0) < 2 {
            continue;
        }
        // Fill what's missing; a different value already there is the owner's.
        let mut fill = |field: &str, v: String| match t.get(field) {
            None => changes.push(change(t, field, vec![v])),
            Some(old) if old == v => {}
            Some(_) => {}
        };
        fill("work", work.clone());
        fill("movement", n.to_string());
        fill("movementname", name.clone());
        if style.movement_titles {
            changes.push(change(t, "title", vec![movement.clone()]));
        }
    }
    if !changes.is_empty() {
        let reason = if style.movement_titles {
            "Work and movement in their own fields; your style guide titles songs by movement"
        } else {
            "Work and movement only in the title; into their own fields"
        };
        out.push(finding(
            a,
            Check::WorkMovement,
            Confidence::Medium,
            Source::Tag {
                field: "title".into(),
            },
            reason.into(),
            changes,
        ));
    }
}

fn years(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    if !style.original_year {
        return;
    }
    let year = |s: &str| s.get(..4).map(str::to_owned);
    let mut changes = Vec::new();
    for t in &a.tracks {
        let (Some(date), Some(orig)) = (t.get("date"), t.get("originaldate")) else {
            continue;
        };
        if year(date) != year(orig)
            && year(orig).is_some_and(|y| y.chars().all(|c| c.is_ascii_digit()))
        {
            changes.push(change(t, "date", vec![orig.to_owned()]));
        }
    }
    if !changes.is_empty() {
        out.push(finding(
            a,
            Check::OriginalYear,
            Confidence::High,
            Source::Tag {
                field: "originaldate".into(),
            },
            "Your style guide wants the original year; the files' original date says so".into(),
            changes,
        ));
    }
}

fn sort_names(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    if !style.sort_the {
        return;
    }
    let mut changes = Vec::new();
    for t in &a.tracks {
        for (field, sort) in [("artist", "artistsort"), ("albumartist", "albumartistsort")] {
            if t.get(sort).is_some() {
                continue;
            }
            if let Some(name) = t.get(field).and_then(text::sort_name) {
                changes.push(change(t, sort, vec![name]));
            }
        }
    }
    if !changes.is_empty() {
        out.push(finding(
            a,
            Check::SortName,
            Confidence::Medium,
            Source::StyleGuide,
            "No sort name; your style guide sorts “The …” under the next word".into(),
            changes,
        ));
    }
}

fn album_artist(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    if a.tracks.is_empty() {
        return;
    }
    let mains: BTreeSet<&str> = a
        .tracks
        .iter()
        .filter_map(|t| t.get("artist"))
        .map(text::main_artist)
        .collect();
    let with: Vec<&Track> = a
        .tracks
        .iter()
        .filter(|t| t.get("albumartist").is_some())
        .collect();
    let flagged_compilation = a.tracks.iter().any(|t| t.get("compilation") == Some("1"));

    if with.is_empty() {
        if !style.fill_album_artist {
            return;
        }
        if mains.len() == 1 {
            let artist = (*mains.iter().next().unwrap_or(&"")).to_owned();
            let changes = a
                .tracks
                .iter()
                .map(|t| change(t, "albumartist", vec![artist.clone()]))
                .collect();
            out.push(finding(
                a,
                Check::MissingAlbumArtist,
                Confidence::High,
                Source::Tag {
                    field: "artist".into(),
                },
                format!("No album artist; every song is by {artist}"),
                changes,
            ));
        } else if mains.len() >= 3 && mains.len() * 2 >= a.tracks.len() {
            let mut changes: Vec<Change> = a
                .tracks
                .iter()
                .map(|t| change(t, "albumartist", vec![style.various_artists.clone()]))
                .collect();
            if !flagged_compilation {
                changes.extend(
                    a.tracks
                        .iter()
                        .map(|t| change(t, "compilation", vec!["1".into()])),
                );
            }
            out.push(finding(
                a,
                Check::MissingAlbumArtist,
                Confidence::Medium,
                Source::StyleGuide,
                format!(
                    "No album artist and {} different artists: credited to {}",
                    mains.len(),
                    style.various_artists
                ),
                changes,
            ));
        } else {
            out.push(finding(
                a,
                Check::MissingAlbumArtist,
                Confidence::Low,
                Source::Tag {
                    field: "artist".into(),
                },
                "No album artist, and the songs' artists don't settle one".into(),
                vec![],
            ));
        }
        return;
    }

    // "X feat. Y" as album artist where X is the album's artist.
    let feats: Vec<&Track> = with
        .iter()
        .copied()
        .filter(|t| t.get("albumartist").is_some_and(text::has_featured))
        .collect();
    let mut fixed_feat = BTreeSet::new();
    if !feats.is_empty() {
        let mut changes = Vec::new();
        for t in &feats {
            let aa = t.get("albumartist").unwrap_or_default();
            let main = text::main_artist(aa);
            let others_agree = a.tracks.iter().any(|o| {
                o.get("albumartist") == Some(main)
                    || o.get("artist").map(text::main_artist) == Some(main)
            });
            if others_agree {
                changes.push(change(t, "albumartist", vec![main.to_owned()]));
                fixed_feat.insert(t.id);
            }
        }
        if !changes.is_empty() {
            out.push(finding(
                a,
                Check::FeaturedAlbumArtist,
                Confidence::High,
                Source::Tag {
                    field: "artist".into(),
                },
                "The album artist names a featured artist; the album is by the main artist".into(),
                changes,
            ));
        }
    }

    // Album artist on some songs only, or differing.
    fn normalised(t: &Track) -> Option<&str> {
        t.get("albumartist").map(text::main_artist)
    }
    let Some((top, n, total)) = most_common(a.tracks.iter().filter_map(normalised)) else {
        return;
    };
    let disagree: Vec<&Track> = a
        .tracks
        .iter()
        .filter(|t| !fixed_feat.contains(&t.id) && normalised(t) != Some(top))
        .collect();
    if disagree.is_empty() {
        return;
    }
    let missing_only = disagree.iter().all(|t| t.get("albumartist").is_none());
    let confidence = if missing_only && n == total {
        Confidence::High
    } else if n * 2 > a.tracks.len() {
        Confidence::Medium
    } else {
        Confidence::Low
    };
    let changes = if confidence == Confidence::Low {
        vec![]
    } else {
        disagree
            .iter()
            .map(|t| change(t, "albumartist", vec![top.to_owned()]))
            .collect()
    };
    out.push(finding(
        a,
        Check::InconsistentAlbumArtist,
        confidence,
        Source::Tag {
            field: "albumartist".into(),
        },
        if missing_only {
            format!("Some songs have no album artist; the rest say {top}")
        } else {
            format!(
                "Album artists differ; {n} of {} songs say {top}",
                a.tracks.len()
            )
        },
        changes,
    ));
}

/// "Various Artists" albums should carry the compilation flag (players group them by it).
fn compilation(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    let va = a
        .tracks
        .iter()
        .all(|t| t.get("albumartist") == Some(style.various_artists.as_str()));
    if !va || a.tracks.is_empty() {
        return;
    }
    let changes: Vec<Change> = a
        .tracks
        .iter()
        .filter(|t| t.get("compilation") != Some("1"))
        .map(|t| change(t, "compilation", vec!["1".into()]))
        .collect();
    if !changes.is_empty() {
        out.push(finding(
            a,
            Check::CompilationFlag,
            Confidence::High,
            Source::Tag {
                field: "albumartist".into(),
            },
            format!(
                "Credited to {} but not marked as a compilation",
                style.various_artists
            ),
            changes,
        ));
    }
}

fn track_numbers(a: &Album, _style: &Style, out: &mut Vec<Finding>) {
    // Missing numbers, from the file name.
    let mut from_files = Vec::new();
    for t in &a.tracks {
        if t.get("tracknumber").is_some() {
            continue;
        }
        // A title prefix was already handled by title_numbers.
        if t.get("title").and_then(text::leading_number).is_some() {
            continue;
        }
        if let Some((disc, n)) = text::file_number(&t.file_name) {
            from_files.push(change(t, "tracknumber", vec![n.to_string()]));
            if let (Some(d), None) = (disc, t.get("discnumber")) {
                from_files.push(change(t, "discnumber", vec![d.to_string()]));
            }
        }
    }
    let missing: Vec<i64> = a
        .tracks
        .iter()
        .filter(|t| {
            t.get("tracknumber").is_none()
                && t.get("title").and_then(text::leading_number).is_none()
        })
        .map(|t| t.id)
        .collect();
    if !from_files.is_empty() {
        out.push(finding(
            a,
            Check::MissingTrackNumber,
            Confidence::Medium,
            Source::FileName,
            "No track number tag; the file names are numbered".into(),
            from_files,
        ));
    } else if !missing.is_empty() {
        let mut f = finding(
            a,
            Check::MissingTrackNumber,
            Confidence::Low,
            Source::Tag {
                field: "tracknumber".into(),
            },
            "No track number, and nothing to take one from".into(),
            vec![],
        );
        f.tracks = missing;
        out.push(f);
    }

    // Duplicates and totals, per disc.
    let mut discs: BTreeMap<u32, Vec<(u32, &Track)>> = BTreeMap::new();
    for t in &a.tracks {
        let disc = t
            .get("discnumber")
            .and_then(text::parse_number)
            .map_or(1, |(d, _)| d);
        if let Some((n, _)) = t.get("tracknumber").and_then(text::parse_number) {
            discs.entry(disc).or_default().push((n, t));
        }
    }
    for (disc, tracks) in &discs {
        let mut seen: HashMap<u32, Vec<i64>> = HashMap::new();
        for (n, t) in tracks {
            seen.entry(*n).or_default().push(t.id);
        }
        let dups: Vec<i64> = seen
            .values()
            .filter(|ids| ids.len() > 1)
            .flatten()
            .copied()
            .collect();
        if !dups.is_empty() {
            let mut f = finding(
                a,
                Check::DuplicateTrackNumbers,
                Confidence::Low,
                Source::Tag {
                    field: "tracknumber".into(),
                },
                format!("Disc {disc} has repeated track numbers: possibly two releases merged"),
                vec![],
            );
            f.tracks = dups;
            out.push(f);
            continue;
        }
        // Track totals aren't guessed: "songs 1 to 9, none missing" is also what half of a
        // split album looks like. A matched release supplies them.
    }
}

fn release_ids(a: &Album, _style: &Style, out: &mut Vec<Finding>) {
    let ids: BTreeSet<&str> = a
        .tracks
        .iter()
        .filter_map(|t| t.get("musicbrainz_albumid"))
        .collect();
    if ids.len() > 1 {
        out.push(finding(
            a,
            Check::ConflictingReleaseIds,
            Confidence::Low,
            Source::Tag {
                field: "musicbrainz_albumid".into(),
            },
            format!("{} different MusicBrainz releases in one album", ids.len()),
            vec![],
        ));
    }
}

fn genres(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    if style.genres.is_empty() && style.genre_map.is_empty() {
        return;
    }
    let mut mapped = Vec::new();
    let mut unknown = BTreeSet::new();
    let mut unknown_tracks = Vec::new();
    for t in &a.tracks {
        let vals = t.values("genre");
        if vals.is_empty() {
            continue;
        }
        let mut after = Vec::new();
        let mut changed = false;
        for v in &vals {
            let lower = v.to_lowercase();
            let to = style
                .genre_map
                .iter()
                .find(|(k, _)| k.to_lowercase() == lower)
                .map(|(_, to)| to.clone())
                .or_else(|| {
                    style
                        .genres
                        .iter()
                        .find(|g| g.to_lowercase() == lower && *g != v)
                        .cloned()
                });
            match to {
                Some(to) if &to != v => {
                    after.push(to);
                    changed = true;
                }
                _ => {
                    if !style.genres.is_empty() && !style.genres.iter().any(|g| g == v) {
                        unknown.insert(v.clone());
                        unknown_tracks.push(t.id);
                    }
                    after.push(v.clone());
                }
            }
        }
        if changed {
            after.dedup();
            mapped.push(change(t, "genre", after));
        }
    }
    if !mapped.is_empty() {
        out.push(finding(
            a,
            Check::Genre,
            Confidence::High,
            Source::StyleGuide,
            "Genre spelled differently from your genre list".into(),
            mapped,
        ));
    }
    if !unknown.is_empty() {
        let mut f = finding(
            a,
            Check::Genre,
            Confidence::Low,
            Source::StyleGuide,
            format!(
                "Not in your genre list: {}",
                unknown.into_iter().collect::<Vec<_>>().join(", ")
            ),
            vec![],
        );
        unknown_tracks.dedup();
        f.tracks = unknown_tracks;
        out.push(f);
    }
}

/// Each genre spelling in the library and how many songs carry it.
pub fn library_genres(albums: &[Album]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for t in albums.iter().flat_map(|a| a.tracks.iter()) {
        for g in t.values("genre") {
            if !g.trim().is_empty() {
                *out.entry(g).or_default() += 1;
            }
        }
    }
    out
}

/// Albums whose title says they're a film, show or game's music ("Original Motion Picture
/// Score") but whose genre says otherwise.
fn soundtracks(albums: &[Album], style: &Style, out: &mut Vec<Finding>) {
    let library = library_genres(albums);
    for a in albums.iter().filter(|a| genre::title_says_soundtrack(a)) {
        let Some(to) = genre::spelling("Soundtrack", None, style, &library) else {
            continue;
        };
        out.extend(genre::propose(
            a,
            "Soundtrack",
            &to,
            Confidence::Medium,
            Source::Tag {
                field: "album".into(),
            },
            "the album title says it's a soundtrack",
        ));
    }
}

fn artwork(a: &Album, style: &Style, out: &mut Vec<Finding>) {
    let largest = a
        .tracks
        .iter()
        .filter_map(|t| t.art)
        .max_by_key(|(w, h)| w.min(h).to_owned());
    match largest {
        None => out.push(finding(
            a,
            Check::MissingArtwork,
            Confidence::Low,
            Source::Tag {
                field: "pictures".into(),
            },
            "No artwork".into(),
            vec![],
        )),
        Some((w, h)) if w.min(h) < style.min_artwork_px => out.push(finding(
            a,
            Check::SmallArtwork,
            Confidence::Low,
            Source::Tag {
                field: "pictures".into(),
            },
            format!("Artwork is only {w}×{h}"),
            vec![],
        )),
        _ => {}
    }
}

/// A use of a spelling: album id, track, field.
type Use<'a> = (i64, &'a Track, &'static str);

/// One artist spelled two ways across the library: the minority spelling becomes the majority's.
fn artist_variants(albums: &[Album], style: &Style, out: &mut Vec<Finding>) {
    // key → spelling → tracks (album id, track) using it.
    let mut groups: BTreeMap<String, BTreeMap<String, Vec<Use<'_>>>> = BTreeMap::new();
    for a in albums {
        for t in &a.tracks {
            for field in ["artist", "albumartist"] {
                if let Some(v) = t.get(field) {
                    let key = text::artist_key(v);
                    if key.is_empty() {
                        continue;
                    }
                    groups
                        .entry(key)
                        .or_default()
                        .entry(v.to_owned())
                        .or_default()
                        .push((a.id, t, field));
                }
            }
        }
    }
    for spellings in groups.values() {
        if spellings.len() < 2 {
            continue;
        }
        // Broken encodings are fixed by their own check.
        if spellings.keys().any(|s| text::fix_mojibake(s).is_some()) {
            continue;
        }
        let preferred = spellings
            .iter()
            .max_by_key(|(s, uses)| {
                (
                    uses.len(),
                    text::has_accents(s),
                    style.prefer_the && s.to_lowercase().starts_with("the "),
                    std::cmp::Reverse((*s).clone()),
                )
            })
            .map(|(s, _)| s.clone())
            .unwrap_or_default();
        let mut by_album: BTreeMap<i64, Vec<Change>> = BTreeMap::new();
        for (spelling, uses) in spellings {
            if *spelling == preferred {
                continue;
            }
            for (album, t, field) in uses {
                by_album
                    .entry(*album)
                    .or_default()
                    .push(change(t, field, vec![preferred.clone()]));
            }
        }
        for (album_id, changes) in by_album {
            let Some(a) = albums.iter().find(|a| a.id == album_id) else {
                continue;
            };
            let before = changes[0].before.first().cloned().unwrap_or_default();
            out.push(finding(
                a,
                Check::ArtistVariant,
                Confidence::Medium,
                Source::Library,
                format!("“{before}” is spelled “{preferred}” elsewhere in the library"),
                changes,
            ));
        }
    }
}

/// Albums with the same title and album artist, apart only by year: the minority year becomes
/// the majority's, so the library shows one album.
fn split_albums(albums: &[Album], out: &mut Vec<Finding>) {
    let key = |a: &Album| -> Option<(String, String)> {
        let t = a.tracks.first()?;
        let title = t.get("album")?.to_lowercase();
        let artist = t.get("albumartist").or_else(|| t.get("artist"))?;
        Some((title, text::artist_key(text::main_artist(artist))))
    };
    let mut groups: BTreeMap<(String, String), Vec<&Album>> = BTreeMap::new();
    for a in albums {
        if let Some(k) = key(a) {
            groups.entry(k).or_default().push(a);
        }
    }
    for group in groups.values().filter(|g| g.len() > 1) {
        let all: Vec<&Track> = group.iter().flat_map(|a| a.tracks.iter()).collect();
        // Only if the track numbers don't collide: two real editions would.
        let mut numbers = BTreeSet::new();
        let collide = all.iter().any(|t| {
            let disc = t.get("discnumber").unwrap_or("1").to_owned();
            match t.get("tracknumber").and_then(text::parse_number) {
                Some((n, _)) => !numbers.insert((disc, n)),
                None => false,
            }
        });
        if collide {
            continue;
        }
        let years = |t: &Track| t.get("date").map(|d| d.chars().take(4).collect::<String>());
        let Some((year, _, _)) = most_common(
            all.iter()
                .filter_map(|t| t.get("date"))
                .map(|d| d.get(..4).unwrap_or(d)),
        ) else {
            continue;
        };
        let year = year.to_owned();
        for a in group {
            let changes: Vec<Change> = a
                .tracks
                .iter()
                .filter(|t| years(t).as_deref() != Some(year.as_str()))
                .map(|t| {
                    let full = all
                        .iter()
                        .filter_map(|o| o.get("date"))
                        .find(|d| d.starts_with(&year))
                        .unwrap_or(&year)
                        .to_owned();
                    change(t, "date", vec![full])
                })
                .collect();
            if !changes.is_empty() {
                out.push(finding(
                    a,
                    Check::SplitAlbum,
                    Confidence::Medium,
                    Source::Tag {
                        field: "date".into(),
                    },
                    format!("Split from the rest of this album by its year; the rest say {year}"),
                    changes,
                ));
            }
        }
    }
}

/// A composer named by surname alone ("Beethoven") where the library has exactly one fuller
/// name ending the same way ("Ludwig van Beethoven"). Two candidates (Johann Strauss I and II
/// both as "… Strauss") leave it alone.
fn composer_variants(albums: &[Album], out: &mut Vec<Finding>) {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for t in albums.iter().flat_map(|a| a.tracks.iter()) {
        if let Some(c) = t.fields.get("composer") {
            names.extend(
                c.iter()
                    .map(String::as_str)
                    .filter(|s| !s.trim().is_empty()),
            );
        }
    }
    let fuller = |short: &str| -> Option<&str> {
        let mut found = names.iter().filter(|f| text::shorter_name_of(short, f));
        let one = found.next()?;
        found.next().is_none().then_some(*one)
    };
    for a in albums {
        let mut changes = Vec::new();
        let mut why = BTreeSet::new();
        for t in &a.tracks {
            let Some(values) = t.fields.get("composer") else {
                continue;
            };
            let fixed: Vec<String> = values
                .iter()
                .map(|v| match fuller(v) {
                    Some(f) => {
                        why.insert(format!("“{v}” → “{f}”"));
                        f.to_owned()
                    }
                    None => v.clone(),
                })
                .collect();
            if &fixed != values {
                changes.push(change(t, "composer", fixed));
            }
        }
        if !changes.is_empty() {
            out.push(finding(
                a,
                Check::ComposerVariant,
                Confidence::Medium,
                Source::Library,
                format!(
                    "The composer's full name as written elsewhere in the library: {}",
                    why.into_iter().collect::<Vec<_>>().join(", ")
                ),
                changes,
            ));
        }
    }
}
