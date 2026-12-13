//! SQLite access: one writer thread owning the only write connection, plus a small pool of
//! read-only connections. WAL mode lets reads proceed while a scan writes, so the UI never waits
//! on the scanner.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{Sender, bounded, unbounded};
use rusqlite::{Connection, OpenFlags, Transaction};

use crate::{Error, Result};

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// Schema migrations, applied in order. Never edit a released step; append a new one.
const MIGRATIONS: &[&str] = &[
    // 1: initial catalogue
    r#"
    CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE roots(
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        added_at INTEGER NOT NULL
    );
    CREATE TABLE albums(
        id INTEGER PRIMARY KEY,
        key TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        albumartist TEXT NOT NULL,
        sort_title TEXT NOT NULL,
        sort_artist TEXT NOT NULL,
        identity_key TEXT NOT NULL,
        year INTEGER,
        date TEXT,
        genre TEXT,
        label TEXT,
        compilation INTEGER NOT NULL DEFAULT 0,
        release_mbid TEXT,
        release_group_mbid TEXT,
        folder TEXT,
        track_count INTEGER NOT NULL DEFAULT 0,
        disc_count INTEGER NOT NULL DEFAULT 1,
        duration_ms INTEGER NOT NULL DEFAULT 0,
        quality TEXT,
        art_hash TEXT,
        added_at INTEGER NOT NULL
    );
    CREATE INDEX albums_sort_artist ON albums(sort_artist, year, sort_title);
    CREATE INDEX albums_sort_title ON albums(sort_title);
    CREATE INDEX albums_added ON albums(added_at DESC);
    CREATE INDEX albums_identity ON albums(identity_key);
    CREATE TABLE tracks(
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        audio_hash TEXT NOT NULL,
        root_id INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
        rel_path TEXT NOT NULL,
        cue_index INTEGER NOT NULL DEFAULT 0,
        start_frame INTEGER,
        end_frame INTEGER,
        size INTEGER NOT NULL,
        mtime INTEGER NOT NULL,
        inode INTEGER NOT NULL,
        container TEXT NOT NULL,
        codec TEXT NOT NULL,
        lossless INTEGER NOT NULL,
        sample_rate INTEGER NOT NULL,
        bit_depth INTEGER,
        float INTEGER NOT NULL DEFAULT 0,
        channels INTEGER NOT NULL,
        dsd_rate INTEGER,
        duration_ms INTEGER NOT NULL,
        bitrate INTEGER NOT NULL,
        quality TEXT NOT NULL,
        title TEXT NOT NULL,
        artist TEXT NOT NULL,
        album TEXT NOT NULL,
        albumartist TEXT NOT NULL,
        composer TEXT NOT NULL,
        genre TEXT NOT NULL,
        year INTEGER,
        track_no INTEGER,
        track_total INTEGER,
        disc_no INTEGER,
        disc_total INTEGER,
        sort_title TEXT NOT NULL,
        sort_artist TEXT NOT NULL,
        sort_album TEXT NOT NULL,
        compilation INTEGER NOT NULL DEFAULT 0,
        album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
        art_hash TEXT,
        legacy_encoding TEXT,
        added_at INTEGER NOT NULL,
        scanned_at INTEGER NOT NULL,
        missing_since INTEGER,
        UNIQUE(root_id, rel_path, cue_index)
    );
    CREATE INDEX tracks_hash ON tracks(audio_hash);
    CREATE INDEX tracks_album ON tracks(album_id, disc_no, track_no);
    -- Partial indexes over present tracks: every list query filters on missing_since IS NULL,
    -- so these cover paging and sorting without touching the table.
    CREATE INDEX tracks_sort_artist ON tracks(sort_artist, sort_album, disc_no, track_no) WHERE missing_since IS NULL;
    CREATE INDEX tracks_sort_title ON tracks(sort_title, sort_artist) WHERE missing_since IS NULL;
    CREATE INDEX tracks_sort_album ON tracks(sort_album, disc_no, track_no) WHERE missing_since IS NULL;
    CREATE INDEX tracks_added ON tracks(added_at DESC) WHERE missing_since IS NULL;
    CREATE INDEX tracks_year ON tracks(year) WHERE missing_since IS NULL;
    CREATE INDEX tracks_codec ON tracks(codec) WHERE missing_since IS NULL;
    CREATE INDEX tracks_container ON tracks(container) WHERE missing_since IS NULL;
    CREATE INDEX tracks_quality ON tracks(quality) WHERE missing_since IS NULL;
    CREATE INDEX tracks_rate ON tracks(sample_rate) WHERE missing_since IS NULL;
    CREATE INDEX tracks_bits ON tracks(bit_depth) WHERE missing_since IS NULL;
    CREATE INDEX tracks_duration ON tracks(duration_ms) WHERE missing_since IS NULL;
    CREATE INDEX tracks_genre ON tracks(genre, sort_artist) WHERE missing_since IS NULL;
    CREATE TABLE tags(
        track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        field TEXT NOT NULL,
        idx INTEGER NOT NULL,
        value TEXT NOT NULL,
        PRIMARY KEY(track_id, field, idx)
    ) WITHOUT ROWID;
    CREATE INDEX tags_field ON tags(field, value);
    CREATE TABLE artwork(
        hash TEXT PRIMARY KEY,
        mime TEXT NOT NULL,
        width INTEGER NOT NULL,
        height INTEGER NOT NULL,
        bytes INTEGER NOT NULL
    );
    CREATE TABLE user_data(
        track_uid TEXT PRIMARY KEY,
        rating INTEGER,
        favourite INTEGER NOT NULL DEFAULT 0,
        play_count INTEGER NOT NULL DEFAULT 0,
        skip_count INTEGER NOT NULL DEFAULT 0,
        last_played INTEGER
    );
    CREATE TABLE play_events(
        id INTEGER PRIMARY KEY,
        track_uid TEXT NOT NULL,
        at INTEGER NOT NULL,
        played_ms INTEGER NOT NULL,
        completed INTEGER NOT NULL
    );
    CREATE INDEX play_events_track ON play_events(track_uid, at);
    CREATE TABLE saved_searches(
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        query TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE VIRTUAL TABLE search USING fts5(
        title, artist, album, albumartist, composer, genre, extra,
        content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2', prefix='1 2 3'
    );
    "#,
    // 2: ReplayGain, from tags ('tags') or measured by Cadenza ('analysis')
    r#"
    ALTER TABLE tracks ADD COLUMN rg_track_gain REAL;
    ALTER TABLE tracks ADD COLUMN rg_track_peak REAL;
    ALTER TABLE tracks ADD COLUMN rg_album_gain REAL;
    ALTER TABLE tracks ADD COLUMN rg_album_peak REAL;
    ALTER TABLE tracks ADD COLUMN rg_source TEXT;
    -- the audio_hash a measurement was made for: it stays valid only while the audio is unchanged
    ALTER TABLE tracks ADD COLUMN rg_hash TEXT;
    CREATE INDEX tracks_no_gain ON tracks(album_id) WHERE rg_track_gain IS NULL AND missing_since IS NULL;
    "#,
    // 3: tag edit history, for undo. Values are JSON arrays; tracks by uid, which survives moves.
    r#"
    CREATE TABLE edit_batches (
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        description TEXT NOT NULL,
        -- the batch this one undid
        undo_of INTEGER REFERENCES edit_batches(id),
        undone INTEGER NOT NULL DEFAULT 0,
        written INTEGER NOT NULL DEFAULT 0,
        failed INTEGER NOT NULL DEFAULT 0,
        finished INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE edit_changes (
        batch_id INTEGER NOT NULL REFERENCES edit_batches(id) ON DELETE CASCADE,
        track_uid TEXT NOT NULL,
        field TEXT NOT NULL,
        old TEXT NOT NULL,
        new TEXT NOT NULL
    );
    CREATE INDEX edit_changes_batch ON edit_changes(batch_id);
    "#,
    // 4: albums with the same title stay apart when sorting songs by album.
    r#"
    DROP INDEX tracks_sort_album;
    CREATE INDEX tracks_sort_album ON tracks(sort_album, album_id, disc_no, track_no) WHERE missing_since IS NULL;
    "#,
    // 5: sync. A listen's sync id is the same on every device, so it's counted once; the trash
    // keeps files for 30 days.
    r#"
    ALTER TABLE play_events ADD COLUMN sync_id TEXT;
    CREATE UNIQUE INDEX play_events_sync ON play_events(sync_id) WHERE sync_id IS NOT NULL;
    CREATE TABLE trash (
        id INTEGER PRIMARY KEY,
        audio_hash TEXT NOT NULL,
        original_path TEXT NOT NULL,
        title TEXT NOT NULL,
        artist TEXT NOT NULL,
        album TEXT NOT NULL,
        trashed_at INTEGER NOT NULL
    );
    "#,
    // 6: playlists. Items name tracks by uid (which survives moves and rescans) and are ordered
    // by fractional position keys, so inserting or moving one never renumbers the others and
    // edits from two devices can merge later.
    r#"
    CREATE TABLE playlists (
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE TABLE playlist_items (
        id INTEGER PRIMARY KEY,
        playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
        track_uid TEXT NOT NULL,
        pos TEXT NOT NULL,
        added_at INTEGER NOT NULL
    );
    CREATE INDEX playlist_items_order ON playlist_items(playlist_id, pos);
    "#,
    // 7: what auto mixes need (docs/AUTO_MIXES.md): richer listens (the UTC offset when it
    // started, so local time of day survives travel; the device; where it was played from;
    // skips), one feature table per audio that generators read instead of files, artwork colours,
    // and what's kept out of mixes and shuffle.
    r#"
    ALTER TABLE play_events ADD COLUMN utc_offset_min INTEGER;
    ALTER TABLE play_events ADD COLUMN device TEXT;
    ALTER TABLE play_events ADD COLUMN source TEXT;
    ALTER TABLE play_events ADD COLUMN source_id TEXT;
    ALTER TABLE play_events ADD COLUMN skipped INTEGER;
    CREATE INDEX play_events_at ON play_events(at);
    CREATE TABLE track_features (
        audio_hash TEXT PRIMARY KEY,
        bpm REAL,
        bpm_conf REAL,
        bpm_source TEXT,
        tempo_steady INTEGER,
        key TEXT,
        key_conf REAL,
        key_source TEXT,
        loudness_lufs REAL,
        lra REAL,
        onset_rate REAL,
        brightness REAL,
        energy REAL,
        colour_family TEXT,
        colour_share REAL,
        colour_l REAL,
        colour_c REAL,
        colour_h REAL,
        original_year INTEGER,
        original_date TEXT,
        broken INTEGER NOT NULL DEFAULT 0,
        analysed_at INTEGER,
        version INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    CREATE INDEX features_bpm ON track_features(bpm);
    CREATE INDEX features_energy ON track_features(energy);
    CREATE INDEX features_colour ON track_features(colour_family, colour_share);
    CREATE INDEX features_year ON track_features(original_year);
    CREATE INDEX features_key ON track_features(key);
    CREATE TABLE art_colours (
        art_hash TEXT PRIMARY KEY,
        colours TEXT NOT NULL,
        family TEXT,
        family_share REAL
    ) WITHOUT ROWID;
    -- kind: track (uid), artist, album (album id), genre; scope: 'mixes', 'shuffle' or a mix id.
    CREATE TABLE exclusions (
        kind TEXT NOT NULL,
        value TEXT NOT NULL,
        scope TEXT NOT NULL,
        PRIMARY KEY (kind, value, scope)
    ) WITHOUT ROWID;
    "#,
    // 8: auto-mix editions (docs/AUTO_MIXES.md §3). One per (mix, period); items name songs by
    // audio hash, which is the same on every device, so synced editions map onto local songs.
    r#"
    CREATE TABLE mix_editions (
        id INTEGER PRIMARY KEY,
        mix_id TEXT NOT NULL,
        period TEXT NOT NULL,
        title TEXT NOT NULL,
        subtitle TEXT NOT NULL,
        header TEXT,
        tint TEXT,
        topic TEXT,
        still_learning INTEGER NOT NULL DEFAULT 0,
        params TEXT NOT NULL DEFAULT '',
        art TEXT NOT NULL DEFAULT '[]',
        duration_ms INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        pinned INTEGER NOT NULL DEFAULT 0,
        synced INTEGER NOT NULL DEFAULT 0,
        UNIQUE (mix_id, period)
    );
    CREATE INDEX mix_editions_mix ON mix_editions(mix_id, created_at DESC);
    CREATE TABLE mix_items (
        edition_id INTEGER NOT NULL REFERENCES mix_editions(id) ON DELETE CASCADE,
        pos INTEGER NOT NULL,
        audio_hash TEXT NOT NULL,
        reason TEXT NOT NULL,
        removed INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (edition_id, pos)
    ) WITHOUT ROWID;
    CREATE TABLE mix_feedback (
        mix_id TEXT NOT NULL,
        audio_hash TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (mix_id, audio_hash)
    ) WITHOUT ROWID;
    "#,
    // 9: artist pictures the owner chose (found online, one of their covers, or their own
    // image). Without one, an artist shows their latest cover.
    r#"
    CREATE TABLE artist_art (
        name TEXT NOT NULL PRIMARY KEY COLLATE NOCASE,
        art_hash TEXT NOT NULL,
        source TEXT NOT NULL,
        set_at INTEGER NOT NULL
    ) WITHOUT ROWID;
    "#,
];

pub(crate) struct Db {
    writer: Sender<Job>,
    readers: Arc<Mutex<Vec<Connection>>>,
    path: PathBuf,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").field("path", &self.path).finish()
    }
}

fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -32000;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(())
}

impl Db {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        // WAL survives crashes without corrupting the database and lets readers run alongside
        // the writer.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        configure(&conn)?;
        migrate(&mut conn)?;

        let (tx, rx) = unbounded::<Job>();
        thread::Builder::new()
            .name("cadenza-db-writer".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job(&mut conn);
                }
            })
            .map_err(Error::Io)?;

        let mut readers = Vec::new();
        for _ in 0..4 {
            let r = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX
                    | OpenFlags::SQLITE_OPEN_URI,
            )?;
            configure(&r)?;
            readers.push(r);
        }
        Ok(Self {
            writer: tx,
            readers: Arc::new(Mutex::new(readers)),
            path: path.to_owned(),
        })
    }

    /// Runs `f` in a transaction on the writer thread and waits for the result.
    pub(crate) fn write<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Transaction<'_>) -> Result<T> + Send + 'static,
    {
        let (done_tx, done_rx) = bounded(1);
        let job: Job = Box::new(move |conn: &mut Connection| {
            let result = (|| {
                let tx = conn.transaction()?;
                let value = f(&tx)?;
                tx.commit()?;
                Ok(value)
            })();
            let _ = done_tx.send(result);
        });
        self.writer.send(job).map_err(|_| Error::Closed)?;
        done_rx.recv().map_err(|_| Error::Closed)?
    }

    /// Runs `f` with a pooled read-only connection (opens an extra one if all are busy).
    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.readers.lock().map_err(|_| Error::Closed)?.pop();
        let conn = match conn {
            Some(c) => c,
            None => {
                let c = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                configure(&c)?;
                c
            }
        };
        let result = f(&conn);
        if let Ok(mut pool) = self.readers.lock() {
            pool.push(conn);
        }
        result
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    if version as usize > MIGRATIONS.len() {
        return Err(Error::Schema(format!(
            "database schema v{version} is newer than this build (v{})",
            MIGRATIONS.len()
        )));
    }
    Ok(())
}

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
