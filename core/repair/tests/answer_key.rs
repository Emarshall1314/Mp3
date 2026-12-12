//! A library with deliberately broken tags, and clean albums with names that look broken but
//! aren't, checked against an answer key: every proposed change must be in the key (at high
//! confidence, ≥ 99%), every broken thing must be found, and clean albums get no changes.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use cadenza_repair::{Album, Check, Confidence, Finding, Style, Track, scan};

struct T<'a> {
    file: &'a str,
    tags: &'a [(&'a str, &'a str)],
    art: Option<(u32, u32)>,
}

const COVER: Option<(u32, u32)> = Some((1200, 1200));

fn album(id: i64, folder: &str, tracks: &[T]) -> Album {
    Album {
        id,
        folder: folder.to_owned(),
        tracks: tracks
            .iter()
            .enumerate()
            .map(|(i, t)| Track {
                id: id * 100 + i as i64,
                file_name: t.file.to_owned(),
                fields: t
                    .tags
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), vec![(*v).to_owned()]))
                    .collect(),
                duration_ms: 200_000,
                art: t.art,
            })
            .collect(),
    }
}

/// (track id, field, new value) for every change that should be proposed.
type Key = BTreeSet<(i64, String, String)>;

fn key(entries: &[(i64, &str, &str)]) -> Key {
    entries
        .iter()
        .map(|(t, f, v)| (*t, (*f).to_owned(), (*v).to_owned()))
        .collect()
}

fn library() -> (Vec<Album>, Key, Vec<i64>) {
    let albums = vec![
        // 1. Mojibake in artist and album; numbers in titles.
        album(
            1,
            "BjÃ¶rk - Homogenic",
            &[
                T {
                    file: "01 Hunter.flac",
                    tags: &[
                        ("title", "01 - Hunter"),
                        ("artist", "BjÃ¶rk"),
                        ("albumartist", "BjÃ¶rk"),
                        ("album", "Homogenic"),
                        ("tracknumber", "1"),
                        ("tracktotal", "2"),
                        ("date", "1997"),
                    ],
                    art: COVER,
                },
                T {
                    file: "02 Jóga.flac",
                    tags: &[
                        ("title", "02 - JÃ³ga"),
                        ("artist", "BjÃ¶rk"),
                        ("albumartist", "BjÃ¶rk"),
                        ("album", "Homogenic"),
                        ("tracknumber", "2"),
                        ("tracktotal", "2"),
                        ("date", "1997"),
                    ],
                    art: COVER,
                },
            ],
        ),
        // 2. No album artist, one artist; no track numbers but numbered files.
        album(
            2,
            "Night Drive",
            &[
                T {
                    file: "01 Night Drive.flac",
                    tags: &[
                        ("title", "Night Drive"),
                        ("artist", "Gamma"),
                        ("album", "Night Drive"),
                    ],
                    art: COVER,
                },
                T {
                    file: "02 Neon.flac",
                    tags: &[
                        ("title", "Neon"),
                        ("artist", "Gamma feat. Delta"),
                        ("album", "Night Drive"),
                    ],
                    art: COVER,
                },
            ],
        ),
        // 3. A compilation with no album artist.
        album(
            3,
            "Summer Hits",
            &[
                T {
                    file: "a.flac",
                    tags: &[
                        ("title", "A"),
                        ("artist", "One"),
                        ("album", "Summer Hits"),
                        ("tracknumber", "1"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
                T {
                    file: "b.flac",
                    tags: &[
                        ("title", "B"),
                        ("artist", "Two"),
                        ("album", "Summer Hits"),
                        ("tracknumber", "2"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
                T {
                    file: "c.flac",
                    tags: &[
                        ("title", "C"),
                        ("artist", "Three"),
                        ("album", "Summer Hits"),
                        ("tracknumber", "3"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
            ],
        ),
        // 4. Featured artist in the album artist on one song; another song missing it.
        album(
            4,
            "Random Access",
            &[
                T {
                    file: "1.flac",
                    tags: &[
                        ("title", "Give Life"),
                        ("artist", "Daft Punk"),
                        ("albumartist", "Daft Punk"),
                        ("album", "Random Access"),
                        ("tracknumber", "1"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
                T {
                    file: "2.flac",
                    tags: &[
                        ("title", "Get Lucky"),
                        ("artist", "Daft Punk feat. Pharrell Williams"),
                        ("albumartist", "Daft Punk feat. Pharrell Williams"),
                        ("album", "Random Access"),
                        ("tracknumber", "2"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
                T {
                    file: "3.flac",
                    tags: &[
                        ("title", "Contact"),
                        ("artist", "Daft Punk"),
                        ("album", "Random Access"),
                        ("tracknumber", "3"),
                        ("tracktotal", "3"),
                    ],
                    art: COVER,
                },
            ],
        ),
        // 5 & 6. One album split by a wrong year on one song; "Beatles" spelled without "The".
        album(
            5,
            "Abbey Road",
            &[
                T {
                    file: "1.flac",
                    tags: &[
                        ("title", "Come Together"),
                        ("artist", "The Beatles"),
                        ("albumartist", "The Beatles"),
                        ("album", "Abbey Road"),
                        ("tracknumber", "1"),
                        ("date", "1969"),
                    ],
                    art: COVER,
                },
                T {
                    file: "2.flac",
                    tags: &[
                        ("title", "Something"),
                        ("artist", "The Beatles"),
                        ("albumartist", "The Beatles"),
                        ("album", "Abbey Road"),
                        ("tracknumber", "2"),
                        ("date", "1969"),
                    ],
                    art: COVER,
                },
            ],
        ),
        album(
            6,
            "Abbey Road",
            &[T {
                file: "3.flac",
                tags: &[
                    ("title", "Maxwell's Silver Hammer"),
                    ("artist", "Beatles"),
                    ("albumartist", "The Beatles"),
                    ("album", "Abbey Road"),
                    ("tracknumber", "3"),
                    ("date", "2019"),
                ],
                art: COVER,
            }],
        ),
        // 7. Various Artists without the compilation flag; a genre spelled off-list.
        album(
            7,
            "Jazz Sampler",
            &[
                T {
                    file: "1.flac",
                    tags: &[
                        ("title", "So What"),
                        ("artist", "Miles Davis"),
                        ("albumartist", "Various Artists"),
                        ("album", "Jazz Sampler"),
                        ("tracknumber", "1"),
                        ("tracktotal", "2"),
                        ("genre", "jazz"),
                    ],
                    art: COVER,
                },
                T {
                    file: "2.flac",
                    tags: &[
                        ("title", "Take Five"),
                        ("artist", "Dave Brubeck"),
                        ("albumartist", "Various Artists"),
                        ("album", "Jazz Sampler"),
                        ("tracknumber", "2"),
                        ("tracktotal", "2"),
                        ("genre", "hip hop"),
                    ],
                    art: COVER,
                },
            ],
        ),
        // --- Clean albums whose names look broken but aren't. ---
        album(
            20,
            "Nena",
            &[
                T {
                    file: "01 99 Luftballons.flac",
                    tags: &[
                        ("title", "99 Luftballons"),
                        ("artist", "Nena"),
                        ("albumartist", "Nena"),
                        ("album", "99 Luftballons"),
                        ("tracknumber", "1"),
                        ("tracktotal", "2"),
                        ("date", "1983"),
                    ],
                    art: COVER,
                },
                T {
                    file: "02 1979.flac",
                    tags: &[
                        ("title", "1979"),
                        ("artist", "Nena"),
                        ("albumartist", "Nena"),
                        ("album", "99 Luftballons"),
                        ("tracknumber", "2"),
                        ("tracktotal", "2"),
                        ("date", "1983"),
                    ],
                    art: COVER,
                },
            ],
        ),
        album(
            21,
            "Motörhead",
            &[
                T {
                    file: "01.flac",
                    tags: &[
                        ("title", "Ace of Spades"),
                        ("artist", "Motörhead"),
                        ("albumartist", "Motörhead"),
                        ("album", "Ace of Spades"),
                        ("tracknumber", "1"),
                        ("tracktotal", "2"),
                        ("date", "1980"),
                    ],
                    art: COVER,
                },
                T {
                    file: "02.flac",
                    tags: &[
                        ("title", "7 Seconds"),
                        ("artist", "Motörhead"),
                        ("albumartist", "Motörhead"),
                        ("album", "Ace of Spades"),
                        ("tracknumber", "2"),
                        ("tracktotal", "2"),
                        ("date", "1980"),
                    ],
                    art: COVER,
                },
            ],
        ),
        album(
            22,
            "The The",
            &[T {
                file: "01.flac",
                tags: &[
                    ("title", "This Is the Day"),
                    ("artist", "The The"),
                    ("albumartist", "The The"),
                    ("album", "Soul Mining"),
                    ("tracknumber", "1"),
                    ("tracktotal", "1"),
                    ("date", "1983"),
                    ("genre", "Rock"),
                ],
                art: COVER,
            }],
        ),
        album(
            23,
            "Simon & Garfunkel",
            &[T {
                file: "01.flac",
                tags: &[
                    ("title", "The Boxer"),
                    ("artist", "Simon & Garfunkel"),
                    ("albumartist", "Simon & Garfunkel"),
                    ("album", "Bridge"),
                    ("tracknumber", "1"),
                    ("tracktotal", "1"),
                    ("date", "1970"),
                    ("genre", "Jazz"),
                ],
                art: COVER,
            }],
        ),
        // 8. Stray spaces; the double space inside a name is collapsed too.
        album(
            8,
            "Delta - Sky",
            &[T {
                file: "01.flac",
                tags: &[
                    ("title", " Blue  Hour "),
                    ("artist", "Delta"),
                    ("albumartist", "Delta"),
                    ("album", "Sky"),
                    ("tracknumber", "1"),
                    ("tracktotal", "1"),
                    ("date", "2001"),
                    ("genre", "Rock"),
                ],
                art: COVER,
            }],
        ),
    ];
    let answers = key(&[
        // 1
        (100, "artist", "Björk"),
        (100, "albumartist", "Björk"),
        (101, "artist", "Björk"),
        (101, "albumartist", "Björk"),
        (100, "title", "Hunter"),
        (101, "title", "Jóga"),
        // 2
        (200, "albumartist", "Gamma"),
        (201, "albumartist", "Gamma"),
        (200, "tracknumber", "1"),
        (201, "tracknumber", "2"),
        // 3
        (300, "albumartist", "Various Artists"),
        (301, "albumartist", "Various Artists"),
        (302, "albumartist", "Various Artists"),
        (300, "compilation", "1"),
        (301, "compilation", "1"),
        (302, "compilation", "1"),
        // 4
        (401, "albumartist", "Daft Punk"),
        (402, "albumartist", "Daft Punk"),
        // 5/6
        (600, "date", "1969"),
        (600, "artist", "The Beatles"),
        // 7
        (700, "compilation", "1"),
        (701, "compilation", "1"),
        (700, "genre", "Jazz"),
        (701, "genre", "Hip-Hop"),
        // 8
        (800, "title", "Blue Hour"),
    ]);
    // Albums that must get no changes.
    let clean = vec![20, 21, 22, 23];
    (albums, answers, clean)
}

fn style() -> Style {
    Style {
        genres: vec!["Jazz".into(), "Hip-Hop".into(), "Rock".into()],
        genre_map: [("hip hop".to_owned(), "Hip-Hop".to_owned())].into(),
        ..Style::default()
    }
}

/// What applying the findings at `min` confidence or above, in order, leaves: the last value
/// per (track, field). Earlier steps (an encoding fix before a number is stripped) compose.
fn proposed(findings: &[Finding], min: Confidence) -> Key {
    let mut last = std::collections::BTreeMap::new();
    for f in findings.iter().filter(|f| f.confidence >= min) {
        for c in &f.changes {
            last.insert((c.track_id, c.field.clone()), c.after.join("; "));
        }
    }
    last.into_iter().map(|((t, f), v)| (t, f, v)).collect()
}

#[test]
fn proposals_match_the_answer_key() {
    let (albums, answers, clean) = library();
    let findings = scan(&albums, &style());

    let high = proposed(&findings, Confidence::High);
    let wrong: Vec<_> = high.difference(&answers).collect();
    let precision = 1.0 - wrong.len() as f64 / high.len().max(1) as f64;
    assert!(
        precision >= 0.99,
        "high-confidence changes not in the key: {wrong:#?}"
    );

    let all = proposed(&findings, Confidence::Medium);
    let wrong: Vec<_> = all.difference(&answers).collect();
    assert!(
        wrong.is_empty(),
        "medium-confidence changes not in the key: {wrong:#?}"
    );

    // Everything broken is found.
    let missed: Vec<_> = answers.difference(&all).collect();
    assert!(missed.is_empty(), "missed: {missed:#?}");

    for f in &findings {
        if clean.contains(&f.album_id) {
            assert!(
                f.changes.is_empty(),
                "clean album {} got {f:#?}",
                f.album_id
            );
        }
        // Every change says where its value came from.
        assert!(!f.reason.is_empty());
    }
}

#[test]
fn flags_without_changes() {
    let albums = vec![
        album(
            1,
            "x",
            &[
                T {
                    file: "a.flac",
                    tags: &[
                        ("title", "A"),
                        ("artist", "X"),
                        ("albumartist", "X"),
                        ("tracknumber", "1"),
                        ("musicbrainz_albumid", "aaa"),
                    ],
                    art: None,
                },
                T {
                    file: "b.flac",
                    tags: &[
                        ("title", "B"),
                        ("artist", "X"),
                        ("albumartist", "X"),
                        ("tracknumber", "1"),
                        ("musicbrainz_albumid", "bbb"),
                    ],
                    art: None,
                },
            ],
        ),
        album(
            2,
            "y",
            &[T {
                file: "a.flac",
                tags: &[
                    ("title", "A"),
                    ("artist", "Y"),
                    ("albumartist", "Y"),
                    ("tracknumber", "1"),
                ],
                art: Some((300, 300)),
            }],
        ),
    ];
    let findings = scan(&albums, &Style::default());
    let checks: BTreeSet<(i64, Check)> = findings.iter().map(|f| (f.album_id, f.check)).collect();
    assert!(checks.contains(&(1, Check::DuplicateTrackNumbers)));
    assert!(checks.contains(&(1, Check::ConflictingReleaseIds)));
    assert!(checks.contains(&(1, Check::MissingArtwork)));
    assert!(checks.contains(&(2, Check::SmallArtwork)));
    assert!(
        findings.iter().all(|f| f.changes.is_empty()),
        "{findings:#?}"
    );
}

/// The style guide's choices: version info in its own field, original years, sort names.
#[test]
fn style_guide_choices() {
    let albums = vec![album(
        30,
        "The Kinks - Village Green",
        &[
            T {
                file: "01.flac",
                tags: &[
                    ("title", "01 - Village Green (Remastered 2018) [Bonus]"),
                    ("artist", "The Kinks"),
                    ("albumartist", "The Kinks"),
                    ("album", "Village Green"),
                    ("tracknumber", "1"),
                    ("tracktotal", "2"),
                    ("date", "2018-11-23"),
                    ("originaldate", "1968-11-22"),
                ],
                art: COVER,
            },
            T {
                file: "02.flac",
                tags: &[
                    ("title", "Picture Book - Mono"),
                    ("artist", "The Kinks"),
                    ("albumartist", "The Kinks"),
                    ("artistsort", "Kinks, The"),
                    ("albumartistsort", "Kinks, The"),
                    ("album", "Village Green"),
                    ("tracknumber", "2"),
                    ("tracktotal", "2"),
                    ("date", "2018-11-23"),
                    ("originaldate", "1968-11-22"),
                ],
                art: COVER,
            },
        ],
    )];
    let style = Style {
        version_in_title: false,
        original_year: true,
        sort_the: true,
        ..Style::default()
    };
    let findings = scan(&albums, &style);
    let expected = key(&[
        (3000, "title", "Village Green"),
        (3000, "subtitle", "Remastered 2018, Bonus"),
        (3001, "title", "Picture Book"),
        (3001, "subtitle", "Mono"),
        (3000, "date", "1968-11-22"),
        (3001, "date", "1968-11-22"),
        (3000, "artistsort", "Kinks, The"),
        (3000, "albumartistsort", "Kinks, The"),
    ]);
    assert_eq!(
        proposed(&findings, Confidence::Medium),
        expected,
        "{findings:#?}"
    );

    // The default puts version info in the title: the dash form gets brackets.
    let findings = scan(&albums, &Style::default());
    let titles: Vec<_> = proposed(&findings, Confidence::Medium)
        .into_iter()
        .filter(|(_, f, _)| f == "title")
        .collect();
    assert_eq!(
        titles,
        vec![
            (
                3000,
                "title".to_owned(),
                "Village Green (Remastered 2018) [Bonus]".to_owned()
            ),
            (3001, "title".to_owned(), "Picture Book (Mono)".to_owned()),
        ]
    );
}

#[test]
fn classical_conventions() {
    let t = |file, title, composer, n| T {
        file,
        tags: Box::leak(Box::new([
            ("title", title),
            ("artist", "Berliner Philharmoniker"),
            ("albumartist", "Berliner Philharmoniker"),
            ("album", "Symphonies 5 & 7"),
            ("composer", composer),
            ("tracknumber", n),
            ("tracktotal", "3"),
        ])),
        art: COVER,
    };
    let albums = vec![
        album(
            40,
            "Beethoven - Symphonies 5 & 7",
            &[
                t(
                    "01.flac",
                    "Symphony No. 5 in C minor, Op. 67: I. Allegro con brio",
                    "Beethoven",
                    "1",
                ),
                t(
                    "02.flac",
                    "Symphony No. 5 in C minor, Op. 67: II. Andante con moto",
                    "Beethoven",
                    "2",
                ),
                // A lone movement of another work: not enough to be sure, left alone.
                t(
                    "03.flac",
                    "Egmont, Op. 84: 1. Overture",
                    "Ludwig van Beethoven",
                    "3",
                ),
            ],
        ),
        // A pop album with a colon and a number: never a movement.
        album(
            41,
            "Band - Songs",
            &[T {
                file: "01.flac",
                tags: &[
                    ("title", "Interlude: 1. Night"),
                    ("artist", "Band"),
                    ("albumartist", "Band"),
                    ("album", "Songs"),
                    ("tracknumber", "1"),
                    ("tracktotal", "1"),
                ],
                art: COVER,
            }],
        ),
    ];
    let work = "Symphony No. 5 in C minor, Op. 67";
    let full = "Ludwig van Beethoven";
    let findings = scan(&albums, &Style::default());
    let expected = key(&[
        (4000, "work", work),
        (4000, "movement", "1"),
        (4000, "movementname", "Allegro con brio"),
        (4001, "work", work),
        (4001, "movement", "2"),
        (4001, "movementname", "Andante con moto"),
        (4000, "composer", full),
        (4001, "composer", full),
    ]);
    assert_eq!(
        proposed(&findings, Confidence::Low),
        expected,
        "{findings:#?}"
    );
    assert!(findings.iter().all(|f| f.confidence < Confidence::High));

    // Titles by movement; composers left as they are.
    let style = Style {
        movement_titles: true,
        full_composer_names: false,
        ..Style::default()
    };
    let got = proposed(&scan(&albums, &style), Confidence::Low);
    assert!(got.contains(&(4000, "title".into(), "I. Allegro con brio".into())));
    assert!(got.contains(&(4001, "title".into(), "II. Andante con moto".into())));
    assert!(!got.iter().any(|(_, f, _)| f == "composer"));
    // Off: nothing classical.
    let style = Style {
        classical_works: false,
        full_composer_names: false,
        ..Style::default()
    };
    assert!(proposed(&scan(&albums, &style), Confidence::Low).is_empty());
}
