use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct BodyHitMap {
    pub front_regions: HashMap<String, f64>,
    pub back_regions: HashMap<String, f64>,
    pub unspecified_regions: HashMap<String, f64>,
    pub inferred_headshots: usize,
}

#[derive(Debug, Clone)]
pub struct OverlayPlayerDamage {
    pub player_id: String,
    pub display_name: String,
    pub team: String,
    pub operator: Option<String>,
    pub primary_weapon: Option<String>,
    pub damage: f64,
    pub damage_received: f64,
    pub killed_in_round: bool,
    pub body_hits: BodyHitMap,
    pub outgoing_body_hits: BodyHitMap,
}

#[derive(Debug, Clone)]
pub struct OverlayRoundData {
    pub round_id: String,
    pub team_a: Vec<OverlayPlayerDamage>,
    pub team_b: Vec<OverlayPlayerDamage>,
    pub team_a_total: f64,
    pub team_b_total: f64,
    pub unattributed_damage: f64,
}

#[derive(Debug, Clone)]
pub struct OverlayMatchData {
    pub match_id: String,
    pub match_dir: PathBuf,
    pub rounds: Vec<String>,
    pub round_data: BTreeMap<String, OverlayRoundData>,
}

#[derive(Debug, Deserialize)]
struct PlayerInfoJson {
    player_id: String,
    display_name: Option<String>,
    team: Option<String>,
}

/// Discover processed match directories under `output_root` (and common workspace paths)
/// by finding directories containing `export-manifest.json`.
pub fn discover_processed_matches(output_root: &Path) -> Vec<PathBuf> {
    let mut search_roots = vec![output_root.to_path_buf()];
    for fallback in [
        "processed_output",
        "processed_rec_output",
        "Output_test",
        ".",
    ] {
        search_roots.push(PathBuf::from(fallback));
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..3 {
            if let Some(d) = dir {
                for sub in [
                    "processed_output",
                    "processed_rec_output",
                    "Output_test",
                    ".",
                ] {
                    search_roots.push(d.join(sub));
                }
                dir = d.parent().map(|p| p.to_path_buf());
            }
        }
    }

    let mut seen = std::collections::BTreeSet::new();
    for root in search_roots {
        if !root.is_dir() {
            continue;
        }
        if root.join("export-manifest.json").exists() {
            if let Ok(canon) = std::fs::canonicalize(&root) {
                seen.insert(canon);
            }
        }
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.filter_map(|e| e.ok()) {
                let p = entry.path();
                if p.is_dir() && p.join("export-manifest.json").exists() {
                    if let Ok(canon) = std::fs::canonicalize(&p) {
                        seen.insert(canon);
                    }
                }
            }
        }
    }
    seen.into_iter().collect()
}

/// Pick the most recently active match directory based on `export_timestamp` in `export-manifest.json`.
pub fn find_latest_match(matches: &[PathBuf]) -> Option<PathBuf> {
    let mut best: Option<(String, PathBuf)> = None;
    for m in matches {
        let manifest_path = m.join("export-manifest.json");
        let ts = std::fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| {
                v.get("export_timestamp")
                    .and_then(|t| t.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        match &best {
            Some((best_ts, _)) if ts <= *best_ts => {}
            _ => best = Some((ts, m.clone())),
        }
    }
    best.map(|(_, p)| p)
}

/// Load a processed match directory once using the existing processor's output files.
pub fn load_processed_match(match_dir: &Path) -> anyhow::Result<OverlayMatchData> {
    let manifest_str = std::fs::read_to_string(match_dir.join("export-manifest.json"))?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest_str)?;
    let match_id = manifest
        .get("match_id")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();

    // Load player registry from players/<ID>/player-info.json
    let mut players: BTreeMap<String, (String, String)> = BTreeMap::new();
    let players_dir = match_dir.join("players");
    if players_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&players_dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let info_path = entry.path().join("player-info.json");
                if info_path.exists() {
                    if let Ok(txt) = std::fs::read_to_string(&info_path) {
                        if let Ok(info) = serde_json::from_str::<PlayerInfoJson>(&txt) {
                            let name = info
                                .display_name
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| info.player_id.clone());
                            let team = info.team.unwrap_or_else(|| "0".to_string());
                            players.insert(info.player_id, (name, team));
                        }
                    }
                }
            }
        }
    }

    // Discover rounds under rounds/<round_id>/damage-events.csv
    let mut rounds = Vec::new();
    let mut round_data = BTreeMap::new();
    let rounds_dir = match_dir.join("rounds");
    if rounds_dir.is_dir() {
        let mut round_dirs: Vec<PathBuf> = std::fs::read_dir(&rounds_dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        round_dirs.sort();

        for rdir in round_dirs {
            let round_id = rdir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("round-01")
                .to_string();
            let dmg_csv = rdir.join("damage-events.csv");
            let mut dmg_by_player: HashMap<String, f64> = HashMap::new();
            let mut unattributed_damage = 0.0f64;

            if dmg_csv.exists() {
                let mut rdr = csv::ReaderBuilder::new()
                    .flexible(true)
                    .from_path(&dmg_csv)?;
                let headers = rdr.headers()?.clone();
                let attacker_idx = headers.iter().position(|h| h == "AttackerID");
                let victim_idx = headers.iter().position(|h| h == "VictimID");
                let contrib_idx = headers.iter().position(|h| h == "DamageScoreContribution");
                let dmg_idx = headers.iter().position(|h| h == "Damage");
                let region_idx = headers.iter().position(|h| h == "HitRegion");
                let side_idx = headers.iter().position(|h| h == "HitSide");
                let lethal_idx = headers.iter().position(|h| h == "Lethal");
                let cause_idx = headers.iter().position(|h| h == "Cause");

                let mut body_by_victim: HashMap<String, BodyHitMap> = HashMap::new();

                for rec in rdr.records().filter_map(|r| r.ok()) {
                    let score = contrib_idx
                        .and_then(|i| rec.get(i))
                        .and_then(|v| v.parse::<f64>().ok())
                        .or_else(|| {
                            dmg_idx
                                .and_then(|i| rec.get(i))
                                .and_then(|v| v.parse::<f64>().ok())
                        })
                        .unwrap_or(0.0);

                    let attacker = attacker_idx
                        .and_then(|i| rec.get(i))
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty());

                    if let Some(pid) = attacker {
                        *dmg_by_player.entry(pid.to_string()).or_insert(0.0) += score;
                    } else {
                        unattributed_damage += score;
                    }

                    if let Some(vid) = victim_idx
                        .and_then(|i| rec.get(i))
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                    {
                        let region_raw = region_idx
                            .and_then(|i| rec.get(i))
                            .unwrap_or("")
                            .trim()
                            .to_lowercase();
                        let side_raw = side_idx
                            .and_then(|i| rec.get(i))
                            .unwrap_or("")
                            .trim()
                            .to_lowercase();
                        let lethal = lethal_idx
                            .and_then(|i| rec.get(i))
                            .map(|s| s.eq_ignore_ascii_case("true"))
                            .unwrap_or(false);
                        let cause = cause_idx.and_then(|i| rec.get(i)).unwrap_or("").trim();

                        let entry = body_by_victim.entry(vid.to_string()).or_default();
                        if region_raw == "head" && lethal && cause.eq_ignore_ascii_case("bullet") {
                            entry.inferred_headshots += 1;
                        } else if let Some(norm_reg) = normalize_body_region(&region_raw) {
                            let target_map = match side_raw.as_str() {
                                "front" => &mut entry.front_regions,
                                "back" => &mut entry.back_regions,
                                _ => &mut entry.unspecified_regions,
                            };
                            *target_map.entry(norm_reg.to_string()).or_insert(0.0) += score;
                        }
                    }
                }

                let mut team_a = Vec::new();
                let mut team_b = Vec::new();
                for (pid, (name, team)) in &players {
                    let dmg = dmg_by_player.get(pid).copied().unwrap_or(0.0);
                    let body_hits = body_by_victim.remove(pid).unwrap_or_default();
                    let item = OverlayPlayerDamage {
                        player_id: pid.clone(),
                        display_name: name.clone(),
                        team: team.clone(),
                        operator: None,
                        primary_weapon: None,
                        damage: dmg,
                        damage_received: 0.0,
                        killed_in_round: false,
                        body_hits,
                        outgoing_body_hits: BodyHitMap::default(),
                    };
                    if team == "0" || team.eq_ignore_ascii_case("A") {
                        team_a.push(item);
                    } else {
                        team_b.push(item);
                    }
                }

                team_a.sort_by(|a, b| {
                    b.damage
                        .partial_cmp(&a.damage)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                team_b.sort_by(|a, b| {
                    b.damage
                        .partial_cmp(&a.damage)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });

                let team_a_total: f64 = team_a.iter().map(|p| p.damage).sum();
                let team_b_total: f64 = team_b.iter().map(|p| p.damage).sum();

                rounds.push(round_id.clone());
                round_data.insert(
                    round_id.clone(),
                    OverlayRoundData {
                        round_id,
                        team_a,
                        team_b,
                        team_a_total,
                        team_b_total,
                        unattributed_damage,
                    },
                );
                continue;
            }

            let mut team_a = Vec::new();
            let mut team_b = Vec::new();
            for (pid, (name, team)) in &players {
                let dmg = dmg_by_player.get(pid).copied().unwrap_or(0.0);
                let item = OverlayPlayerDamage {
                    player_id: pid.clone(),
                    display_name: name.clone(),
                    team: team.clone(),
                    operator: None,
                    primary_weapon: None,
                    damage: dmg,
                    damage_received: 0.0,
                    killed_in_round: false,
                    body_hits: BodyHitMap::default(),
                    outgoing_body_hits: BodyHitMap::default(),
                };
                if team == "0" || team.eq_ignore_ascii_case("A") {
                    team_a.push(item);
                } else {
                    team_b.push(item);
                }
            }

            team_a.sort_by(|a, b| {
                b.damage
                    .partial_cmp(&a.damage)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            team_b.sort_by(|a, b| {
                b.damage
                    .partial_cmp(&a.damage)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            let team_a_total: f64 = team_a.iter().map(|p| p.damage).sum();
            let team_b_total: f64 = team_b.iter().map(|p| p.damage).sum();

            rounds.push(round_id.clone());
            round_data.insert(
                round_id.clone(),
                OverlayRoundData {
                    round_id,
                    team_a,
                    team_b,
                    team_a_total,
                    team_b_total,
                    unattributed_damage,
                },
            );
        }
    }

    Ok(OverlayMatchData {
        match_id,
        match_dir: match_dir.to_path_buf(),
        rounds,
        round_data,
    })
}

fn normalize_body_region(raw: &str) -> Option<&'static str> {
    match raw {
        "head" => Some("head"),
        "upper_torso" => Some("upper_torso"),
        "lower_torso" | "pelvis" => Some("lower_torso"),
        "left_arm" => Some("left_arm"),
        "right_arm" => Some("right_arm"),
        "left_thigh" | "left_foot" | "left_leg" => Some("left_leg"),
        "right_thigh" | "right_foot" | "right_leg" => Some("right_leg"),
        _ => None,
    }
}
