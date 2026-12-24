use crate::analysis::MatchAnalysis;
use chrono::Utc;
use rusqlite::{params, Connection};
use std::path::Path;

pub fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS matches (
            match_id TEXT PRIMARY KEY,
            map TEXT,
            game_version TEXT,
            season TEXT,
            players_count INTEGER,
            rounds_count INTEGER
        );
        CREATE TABLE IF NOT EXISTS player_stats (
            match_id TEXT,
            player_id TEXT,
            player_name TEXT,
            team TEXT,
            rounds_played INTEGER,
            kills INTEGER,
            deaths INTEGER,
            headshots INTEGER,
            damage_dealt REAL,
            damage_received REAL,
            PRIMARY KEY (match_id, player_id)
        );
        CREATE TABLE IF NOT EXISTS processed_replays (
            canonical_path TEXT PRIMARY KEY,
            file_size INTEGER NOT NULL,
            file_hash TEXT NOT NULL,
            status TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            error_message TEXT
        );",
    )
}

pub fn is_replay_processed(
    db_path: &Path,
    canonical_path: &str,
    file_size: u64,
    file_hash: &str,
) -> rusqlite::Result<bool> {
    if !db_path.exists() {
        return Ok(false);
    }
    let conn = Connection::open(db_path)?;
    ensure_schema(&conn)?;
    let mut stmt = conn.prepare(
        "SELECT status, file_size, file_hash FROM processed_replays WHERE canonical_path = ?1",
    )?;
    let mut rows = stmt.query(params![canonical_path])?;
    if let Some(row) = rows.next()? {
        let status: String = row.get(0)?;
        let sz: i64 = row.get(1)?;
        let h: String = row.get(2)?;
        return Ok(status == "success" && sz == file_size as i64 && h == file_hash);
    }
    Ok(false)
}

pub fn record_replay_status(
    db_path: &Path,
    canonical_path: &str,
    file_size: u64,
    file_hash: &str,
    status: &str,
    error_message: Option<&str>,
) -> rusqlite::Result<()> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(db_path)?;
    ensure_schema(&conn)?;
    conn.execute(
        "INSERT OR REPLACE INTO processed_replays
         (canonical_path, file_size, file_hash, status, updated_at, error_message)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            canonical_path,
            file_size as i64,
            file_hash,
            status,
            Utc::now().to_rfc3339(),
            error_message
        ],
    )?;
    Ok(())
}

pub fn save_to_sqlite(db_path: &Path, analysis: &MatchAnalysis) -> rusqlite::Result<()> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(db_path)?;

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS matches (
            match_id TEXT PRIMARY KEY,
            map TEXT,
            game_version TEXT,
            season TEXT,
            players_count INTEGER,
            rounds_count INTEGER
        );
        CREATE TABLE IF NOT EXISTS player_stats (
            match_id TEXT,
            player_id TEXT,
            player_name TEXT,
            team TEXT,
            rounds_played INTEGER,
            kills INTEGER,
            deaths INTEGER,
            headshots INTEGER,
            damage_dealt REAL,
            damage_received REAL,
            PRIMARY KEY (match_id, player_id)
        );",
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO matches (match_id, map, game_version, season, players_count, rounds_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            analysis.match_id,
            analysis.map,
            analysis.game_version,
            analysis.season,
            analysis.players.len() as i64,
            analysis.rounds.len() as i64
        ],
    )?;

    for ps in &analysis.player_stats {
        conn.execute(
            "INSERT OR REPLACE INTO player_stats
             (match_id, player_id, player_name, team, rounds_played, kills, deaths, headshots, damage_dealt, damage_received)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                ps.match_id,
                ps.player_id,
                ps.player_name,
                ps.team,
                ps.rounds_played as i64,
                ps.kills as i64,
                ps.deaths as i64,
                ps.headshots as i64,
                ps.damage_dealt,
                ps.damage_received
            ],
        )?;
    }

    Ok(())
}
