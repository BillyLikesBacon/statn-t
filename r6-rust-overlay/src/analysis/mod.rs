use crate::discovery::{extract_round_id, DiscoveredFiles};
use crate::models::{
    AttributionConfidence, CanonicalDamageEvent, CanonicalKillEvent, HealthDiscrepancy,
    HealthRecord, PlayerIdentity, PlayerRoundMetadata, PlayerStats, RawRecord, ReplayAction,
    ReplayBlast, ReplayEvent, RoundSummary, ValidationReport,
};
use crate::parser::csv_parser::parse_csv_file;
use crate::parser::json_parser::parse_json_file;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

pub const KNOWN_HIT_REGIONS: &[&str] = &[
    "head",
    "upper_torso",
    "lower_torso",
    "pelvis",
    "right_arm",
    "left_arm",
    "right_thigh",
    "left_thigh",
    "right_foot",
    "left_foot",
];

#[derive(Debug)]
pub struct MatchAnalysis {
    pub match_id: String,
    pub recorded_by_player: Option<String>,
    pub team_names: Option<Vec<String>>,
    pub mode: Option<String>,
    pub game_version: Option<String>,
    pub season: Option<String>,
    pub map: Option<String>,
    pub players: BTreeMap<String, PlayerIdentity>,
    pub rounds: Vec<RoundSummary>,
    pub damage_events: Vec<CanonicalDamageEvent>,
    pub kill_events: Vec<CanonicalKillEvent>,
    pub health_records: Vec<HealthRecord>,
    pub health_discrepancies: Vec<HealthDiscrepancy>,
    pub player_stats: Vec<PlayerStats>,
    pub events: Vec<ReplayEvent>,
    pub actions: Vec<ReplayAction>,
    pub blasts: Vec<ReplayBlast>,
    pub other_datasets: HashMap<String, Vec<RawRecord>>,
    pub raw_json: HashMap<String, Value>,
    pub validation: ValidationReport,
}

#[derive(Debug, Default, Clone)]
struct ParsedRoundMetadata {
    round_number: Option<u32>,
    mode: Option<String>,
    preparation_phase_duration: Option<f64>,
    action_phase_duration: Option<f64>,
    end_phase_duration: Option<f64>,
    plant_timestamp: Option<f64>,
    plant_clock: Option<String>,
}

pub fn classify_inferred_headshot(
    hit_region: Option<&str>,
    lethal: Option<bool>,
    cause: Option<&str>,
) -> bool {
    let is_head = hit_region
        .map(|r| r.eq_ignore_ascii_case("head"))
        .unwrap_or(false);
    let is_lethal = lethal.unwrap_or(false);
    let is_bullet = cause
        .map(|c| c.eq_ignore_ascii_case("bullet"))
        .unwrap_or(false);
    is_head && is_lethal && is_bullet
}

pub fn analyze_export(
    discovered: &DiscoveredFiles,
    exporter_warnings: Vec<String>,
    season_warnings: Vec<String>,
) -> MatchAnalysis {
    let mut match_id = "Match-Unknown".to_string();
    let mut recorded_by_player: Option<String> = None;
    let mut team_names: Option<Vec<String>> = None;
    let mut mode: Option<String> = None;
    let mut game_version: Option<String> = None;
    let mut season: Option<String> = None;
    let mut map: Option<String> = None;
    let mut round_metadata: HashMap<String, ParsedRoundMetadata> = HashMap::new();
    let mut raw_json: HashMap<String, Value> = HashMap::new();

    let mut players: BTreeMap<String, PlayerIdentity> = BTreeMap::new();
    let mut parsed_files = 0usize;
    let mut parsed_records = 0usize;
    let mut malformed_records = 0usize;

    // 1. Parse JSON files (identity.json, round.json)
    for json_path in &discovered.json_files {
        if let Ok(val) = parse_json_file(json_path) {
            parsed_files += 1;
            let fname = json_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let rel_key = json_path
                .strip_prefix(&discovered.root)
                .unwrap_or(json_path)
                .display()
                .to_string();
            raw_json.insert(rel_key, val.clone());
            if fname == "identity.json" {
                if let Some(mid) = val.get("match_id").and_then(|v| v.as_str()) {
                    if !mid.is_empty() {
                        match_id = mid.to_string();
                    }
                }
                if recorded_by_player.is_none() {
                    recorded_by_player = val
                        .get("recorded_by")
                        .and_then(|recorded_by| recorded_by.get("player"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                if team_names.is_none() {
                    team_names = val
                        .get("team_names")
                        .and_then(Value::as_array)
                        .map(|names| {
                            names
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        });
                }
                if let Some(arr) = val.get("players").and_then(|v| v.as_array()) {
                    for p in arr {
                        let pid = p
                            .get("player")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        if pid.is_empty() {
                            continue;
                        }
                        let name = p
                            .get("name")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or("Unknown")
                            .to_string();
                        let profile_id = p
                            .get("profile_id")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        let account_id = p
                            .get("account_id")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());

                        let entry = players
                            .entry(pid.clone())
                            .or_insert_with(|| PlayerIdentity {
                                match_id: match_id.clone(),
                                player_id: pid.clone(),
                                display_name: name.clone(),
                                profile_id: profile_id.clone(),
                                account_id: account_id.clone(),
                                team: None,
                                side: None,
                                operators_by_round: HashMap::new(),
                                round_metadata_by_round: HashMap::new(),
                                rounds_played: Vec::new(),
                                source_files: Vec::new(),
                            });
                        if entry.display_name == "Unknown" && name != "Unknown" {
                            entry.display_name = name;
                        }
                        if entry.profile_id.is_none() {
                            entry.profile_id = profile_id;
                        }
                        if entry.account_id.is_none() {
                            entry.account_id = account_id;
                        }
                        let src = json_path.display().to_string();
                        if !entry.source_files.contains(&src) {
                            entry.source_files.push(src);
                        }
                    }
                }
            } else if fname == "round.json" {
                if let Some(round_id) = extract_round_id(&discovered.root, json_path) {
                    let metadata = round_metadata.entry(round_id).or_default();
                    metadata.round_number = val
                        .get("round")
                        .and_then(Value::as_u64)
                        .and_then(|number| u32::try_from(number).ok())
                        .or_else(|| {
                            val.get("round")
                                .and_then(Value::as_str)
                                .and_then(|number| number.parse::<u32>().ok())
                        });
                    metadata.mode = val.get("mode").and_then(Value::as_str).map(str::to_string);
                    if let Some(phases) = val.get("phases").and_then(Value::as_array) {
                        for phase in phases {
                            let Some(name) = phase.get("name").and_then(Value::as_str) else {
                                continue;
                            };
                            let duration = phase.get("duration").and_then(Value::as_f64);
                            match name {
                                "prep" => metadata.preparation_phase_duration = duration,
                                "action" => metadata.action_phase_duration = duration,
                                "end" => metadata.end_phase_duration = duration,
                                _ => {}
                            }
                        }
                    }
                }
                if mode.is_none() {
                    mode = val.get("mode").and_then(Value::as_str).map(str::to_string);
                }
                if game_version.is_none() {
                    game_version = val
                        .get("game_version")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if season.is_none() {
                    season = val
                        .get("season")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
                if map.is_none() {
                    map = val
                        .get("map")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
            }
        }
    }

    // Ensure all players have the resolved match_id
    for p in players.values_mut() {
        p.match_id = match_id.clone();
    }

    // 2. Parse all CSV files
    let mut round_players_records: Vec<(String, RawRecord)> = Vec::new();
    let mut wounds_records: Vec<(String, RawRecord)> = Vec::new();
    let mut root_damage_records: Vec<RawRecord> = Vec::new();
    let mut round_kills_records: Vec<(String, RawRecord)> = Vec::new();
    let mut root_kills_records: Vec<RawRecord> = Vec::new();
    let mut rounds_records: Vec<RawRecord> = Vec::new();
    let mut health_records: Vec<HealthRecord> = Vec::new();
    let mut events: Vec<ReplayEvent> = Vec::new();
    let mut actions: Vec<ReplayAction> = Vec::new();
    let mut blasts: Vec<ReplayBlast> = Vec::new();
    let mut other_datasets: HashMap<String, Vec<RawRecord>> = HashMap::new();

    for csv_path in &discovered.csv_files {
        let round_id =
            extract_round_id(&discovered.root, csv_path).unwrap_or_else(|| "root".to_string());
        let fname = csv_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        match parse_csv_file(csv_path) {
            Ok(out) => {
                parsed_files += 1;
                parsed_records += out.records.len();
                malformed_records += out.malformed_count;

                let rel_key = csv_path
                    .strip_prefix(&discovered.root)
                    .unwrap_or(csv_path)
                    .display()
                    .to_string();
                let raw_records = out.records;
                other_datasets.insert(rel_key, raw_records.clone());

                if fname == "players.csv" && round_id != "root" {
                    for rec in raw_records {
                        round_players_records.push((round_id.clone(), rec));
                    }
                } else if fname == "wounds.csv" {
                    for rec in raw_records {
                        wounds_records.push((round_id.clone(), rec));
                    }
                } else if fname == "damage.csv" && round_id == "root" {
                    root_damage_records.extend(raw_records);
                } else if fname == "kills.csv" && round_id != "root" {
                    for rec in raw_records {
                        round_kills_records.push((round_id.clone(), rec));
                    }
                } else if fname == "kills.csv" && round_id == "root" {
                    root_kills_records.extend(raw_records);
                } else if fname == "rounds.csv" {
                    rounds_records.extend(raw_records);
                } else if fname == "health.csv" && round_id != "root" {
                    for rec in raw_records {
                        if let Some(pid) = rec.get("player") {
                            health_records.push(HealthRecord {
                                match_id: match_id.clone(),
                                round_id: round_id.clone(),
                                timestamp: rec.get_f64("t"),
                                player_id: pid.to_string(),
                                health: rec.get_f64("health"),
                                max_health: rec.get_f64("max_health"),
                                state: rec.get("state").map(|s| s.to_string()),
                                cause: rec.get("cause").map(|s| s.to_string()),
                                by: rec.get("by").map(|s| s.to_string()),
                                source_file: rec.source_file.clone(),
                                source_row: rec.row_number,
                            });
                        }
                    }
                } else if fname == "events.csv" {
                    for rec in &raw_records {
                        events.push(ReplayEvent {
                            round_id: (round_id != "root").then(|| round_id.clone()),
                            timestamp: rec.get_f64("t"),
                            round_clock: rec.get("clock").map(str::to_string),
                            event_type: rec.get("type").map(str::to_string),
                            player_id: rec.get("player").map(str::to_string),
                            target_id: rec.get("target").map(str::to_string),
                            detail: rec.get("detail").map(str::to_string),
                            weapon: rec.get("weapon").map(str::to_string),
                            weapon_id: rec.get("weapon_id").map(str::to_string),
                            headshot: rec.get_bool("headshot"),
                            confidence: rec.get("confidence").map(str::to_string),
                            source_file: make_relative_path(&discovered.root, &rec.source_file),
                            source_row: rec.row_number,
                        });
                    }
                } else if fname == "actions.csv" {
                    for rec in &raw_records {
                        actions.push(ReplayAction {
                            round_id: (round_id != "root").then(|| round_id.clone()),
                            timestamp: rec.get_f64("t"),
                            player_id: rec.get("player").map(str::to_string),
                            action: rec.get("action").map(str::to_string),
                            phase: rec.get("phase").map(str::to_string),
                            item_id: rec.get("item_id").map(str::to_string),
                            item: rec.get("item").map(str::to_string),
                            ability_ammo: rec.get("ability_ammo").map(str::to_string),
                            ability_charge: rec.get("ability_charge").map(str::to_string),
                            tablet: rec.get("tablet").map(str::to_string),
                            source_file: make_relative_path(&discovered.root, &rec.source_file),
                            source_row: rec.row_number,
                        });
                    }
                } else if fname == "blasts.csv" {
                    for rec in &raw_records {
                        blasts.push(ReplayBlast {
                            round_id: (round_id != "root").then(|| round_id.clone()),
                            timestamp: rec.get_f64("t"),
                            effect: rec.get("effect").map(str::to_string),
                            gadget: rec.get("gadget").map(str::to_string),
                            destroys: rec.get("destroys").map(str::to_string),
                            player_id: rec.get("player").map(str::to_string),
                            player_by: rec.get("player_by").map(str::to_string),
                            x: rec.get_f64("x"),
                            y: rec.get_f64("y"),
                            z: rec.get_f64("z"),
                            surface: rec.get("surface").map(str::to_string),
                            hits: rec.get("hits").map(str::to_string),
                            source_file: make_relative_path(&discovered.root, &rec.source_file),
                            source_row: rec.row_number,
                        });
                    }
                }
            }
            Err(_) => {
                malformed_records += 1;
            }
        }
    }

    // 3. Enrich player registry from round players.csv
    for (round_id, rec) in &round_players_records {
        if let Some(pid) = rec.get("player") {
            let entry = players
                .entry(pid.to_string())
                .or_insert_with(|| PlayerIdentity {
                    match_id: match_id.clone(),
                    player_id: pid.to_string(),
                    display_name: "Unknown".to_string(),
                    profile_id: None,
                    account_id: None,
                    team: None,
                    side: None,
                    operators_by_round: HashMap::new(),
                    round_metadata_by_round: HashMap::new(),
                    rounds_played: Vec::new(),
                    source_files: Vec::new(),
                });
            if entry.team.is_none() {
                entry.team = rec.get("team").map(|s| s.to_string());
            }
            if entry.side.is_none() {
                entry.side = rec.get("side").map(|s| s.to_string());
            }
            if let Some(op) = rec.get("operator") {
                entry
                    .operators_by_round
                    .insert(round_id.clone(), op.to_string());
            }
            entry.round_metadata_by_round.insert(
                round_id.clone(),
                PlayerRoundMetadata {
                    team: rec.get("team").map(str::to_string),
                    side: rec.get("side").map(str::to_string),
                    operator: rec.get("operator").map(str::to_string),
                    portrait_id: rec.get("portrait_id").map(str::to_string),
                    primary_weapon_id: rec.get("primary_weapon_id").map(str::to_string),
                    primary_weapon: rec.get("primary_weapon").map(str::to_string),
                    secondary_weapon_id: rec.get("secondary_weapon_id").map(str::to_string),
                    secondary_weapon: rec.get("secondary_weapon").map(str::to_string),
                    primary_gadget_id: rec.get("primary_gadget_id").map(str::to_string),
                    primary_gadget: rec.get("primary_gadget").map(str::to_string),
                    secondary_gadget_id: rec.get("secondary_gadget_id").map(str::to_string),
                    secondary_gadget: rec.get("secondary_gadget").map(str::to_string),
                    gadget_weapon_id: rec.get("gadget_weapon_id").map(str::to_string),
                    gadget_weapon: rec.get("gadget_weapon").map(str::to_string),
                },
            );
            if !entry.rounds_played.contains(round_id) {
                entry.rounds_played.push(round_id.clone());
            }
            if !entry.source_files.contains(&rec.source_file) {
                entry.source_files.push(rec.source_file.clone());
            }
        }
    }

    // Helper to resolve player name
    let resolve_name =
        |pid: &str| -> Option<String> { players.get(pid).map(|p| p.display_name.clone()) };

    // 4. Build canonical damage events (wounds.csv preferred, else root damage.csv)
    let mut damage_events: Vec<CanonicalDamageEvent> = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();
    let mut duplicate_candidates = 0usize;

    if !wounds_records.is_empty() {
        for (round_id, rec) in &wounds_records {
            let victim_id = rec
                .get("target")
                .or_else(|| rec.get("player"))
                .unwrap_or("Unknown")
                .to_string();
            let attacker_id = rec
                .get("attacker")
                .or_else(|| rec.get("by"))
                .map(|s| s.to_string());
            let ts = rec.get_f64("t");
            let damage = rec.get_f64("damage");
            let lethal = rec.get_bool("lethal");
            let hit_region = rec
                .get("region")
                .or_else(|| rec.get("hit_region"))
                .map(|s| s.to_string());
            let cause = rec.get("cause").map(|s| s.to_string());
            let inferred_hs =
                classify_inferred_headshot(hit_region.as_deref(), lethal, cause.as_deref());

            let key = format!(
                "{}|{}|{:?}|{:?}|{}|{:?}",
                match_id, round_id, ts, attacker_id, victim_id, damage
            );
            let is_unique = seen_keys.insert(key.clone());
            if !is_unique {
                duplicate_candidates += 1;
            }
            let deduplication_status = if is_unique {
                "unique".to_string()
            } else {
                "duplicate_candidate".to_string()
            };
            let damage_score_contribution = if is_unique {
                damage.unwrap_or(0.0).max(0.0)
            } else {
                0.0
            };
            let event_id = hash_event_id(&key, rec.row_number);

            let (attribution_confidence, attribution_method) = if attacker_id.is_some() {
                (
                    AttributionConfidence::Observed,
                    "exported_wound_record".to_string(),
                )
            } else {
                (AttributionConfidence::Unknown, "unattributed".to_string())
            };
            let rel_source = make_relative_path(&discovered.root, &rec.source_file);

            damage_events.push(CanonicalDamageEvent {
                event_id,
                match_id: match_id.clone(),
                round_id: round_id.clone(),
                timestamp: ts,
                round_clock: rec.get("clock").map(|s| s.to_string()),
                attacker_name: attacker_id.as_deref().and_then(resolve_name),
                attacker_id,
                victim_name: resolve_name(&victim_id),
                victim_id,
                weapon: rec.get("weapon").map(|s| s.to_string()),
                damage,
                damage_score_contribution,
                health_after_hit: rec
                    .get_f64("health")
                    .or_else(|| rec.get_f64("health_after_hit")),
                lethal,
                hit_zone: rec
                    .get("zone")
                    .or_else(|| rec.get("hit_zone"))
                    .map(|s| s.to_string()),
                hit_region,
                hit_side: rec
                    .get("side")
                    .or_else(|| rec.get("hit_side"))
                    .map(|s| s.to_string()),
                damage_class: rec.get("damage_class").map(|s| s.to_string()),
                cause,
                x: rec.get_f64("x"),
                y: rec.get_f64("y"),
                z: rec.get_f64("z"),
                inferred_headshot: inferred_hs,
                attribution_confidence,
                attribution_method,
                health_validation: "unavailable".to_string(),
                deduplication_status,
                source_file: rel_source,
                source_row: rec.row_number,
            });
        }
    } else {
        for rec in &root_damage_records {
            let round_num = rec.get("round").unwrap_or("1");
            let round_id = format!("round-{:02}", round_num.parse::<usize>().unwrap_or(1));
            let attacker_id = rec.get("player").map(|s| s.to_string());
            let victim_id = rec.get("target").unwrap_or("Unknown").to_string();
            let ts = rec.get_f64("t");
            let damage = rec.get_f64("damage");
            let health_after = rec.get_f64("health");
            let lethal = health_after.map(|h| h <= 0.0);

            let key = format!(
                "{}|{}|{:?}|{:?}|{}|{:?}",
                match_id, round_id, ts, attacker_id, victim_id, damage
            );
            let is_unique = seen_keys.insert(key.clone());
            if !is_unique {
                duplicate_candidates += 1;
            }
            let deduplication_status = if is_unique {
                "unique".to_string()
            } else {
                "duplicate_candidate".to_string()
            };
            let damage_score_contribution = if is_unique {
                damage.unwrap_or(0.0).max(0.0)
            } else {
                0.0
            };
            let event_id = hash_event_id(&key, rec.row_number);

            let (attribution_confidence, attribution_method) = if attacker_id.is_some() {
                (
                    AttributionConfidence::Inferred,
                    "shot_trajectory_match".to_string(),
                )
            } else {
                (AttributionConfidence::Unknown, "unattributed".to_string())
            };
            let rel_source = make_relative_path(&discovered.root, &rec.source_file);

            damage_events.push(CanonicalDamageEvent {
                event_id,
                match_id: match_id.clone(),
                round_id,
                timestamp: ts,
                round_clock: rec.get("clock").map(|s| s.to_string()),
                attacker_name: attacker_id.as_deref().and_then(resolve_name),
                attacker_id,
                victim_name: resolve_name(&victim_id),
                victim_id,
                weapon: None,
                damage,
                damage_score_contribution,
                health_after_hit: health_after,
                lethal,
                hit_zone: None,
                hit_region: None,
                hit_side: None,
                damage_class: None,
                cause: None,
                x: rec.get_f64("x"),
                y: rec.get_f64("y"),
                z: rec.get_f64("z"),
                inferred_headshot: false,
                attribution_confidence,
                attribution_method,
                health_validation: "unavailable".to_string(),
                deduplication_status,
                source_file: rel_source,
                source_row: rec.row_number,
            });
        }
    }

    // 5. Build canonical kill events (prefer round kills.csv, fallback to root kills.csv)
    let mut kill_events: Vec<CanonicalKillEvent> = Vec::new();
    let kills_source: Vec<(String, &RawRecord)> = if !round_kills_records.is_empty() {
        round_kills_records
            .iter()
            .map(|(r, rec)| (r.clone(), rec))
            .collect()
    } else {
        root_kills_records
            .iter()
            .map(|rec| {
                let rnum = rec
                    .get("round")
                    .unwrap_or("1")
                    .parse::<usize>()
                    .unwrap_or(1);
                (format!("round-{:02}", rnum), rec)
            })
            .collect()
    };

    for (round_id, rec) in kills_source {
        let killer_id = rec.get("player").map(|s| s.to_string());
        let victim_id = rec.get("target").unwrap_or("Unknown").to_string();
        let hit_region = rec.get("region").map(|s| s.to_string());
        let hs = rec.get_bool("headshot");
        let inferred_hs = hs.unwrap_or(false)
            || classify_inferred_headshot(hit_region.as_deref(), Some(true), Some("bullet"));

        kill_events.push(CanonicalKillEvent {
            match_id: match_id.clone(),
            round_id,
            timestamp: rec.get_f64("t"),
            round_clock: rec.get("clock").map(|s| s.to_string()),
            killer_name: killer_id.as_deref().and_then(resolve_name),
            killer_id,
            victim_name: resolve_name(&victim_id),
            victim_id,
            credited_to: rec.get("credited_to").map(|s| s.to_string()),
            weapon: rec.get("weapon").map(|s| s.to_string()),
            damage: rec.get_f64("damage"),
            weapon_slot: rec.get("weapon_slot").map(str::to_string),
            kill_type: rec.get("hit_words").map(|s| s.to_string()),
            headshot: hs,
            lethal: rec.get_bool("lethal"),
            inferred_headshot: inferred_hs,
            exporter_confidence: rec.get("confidence").map(str::to_string),
            attribution_method: rec
                .get("attribution_method")
                .or_else(|| rec.get("method"))
                .map(str::to_string),
            killer_operator: rec.get("player_operator").map(str::to_string),
            victim_operator: rec.get("target_operator").map(str::to_string),
            distance: rec.get_f64("distance"),
            killer_x: rec.get_f64("player_x"),
            killer_y: rec.get_f64("player_y"),
            killer_z: rec.get_f64("player_z"),
            victim_x: rec.get_f64("target_x"),
            victim_y: rec.get_f64("target_y"),
            victim_z: rec.get_f64("target_z"),
            killer_room: rec.get("player_room").map(str::to_string),
            victim_room: rec.get("target_room").map(str::to_string),
            hit_zone: rec.get("zone").map(str::to_string),
            hit_region,
            hit_side: rec.get("side").map(str::to_string),
            damage_class: rec.get("damage_class").map(str::to_string),
            cause: rec.get("cause").map(str::to_string),
            killer_rappel: rec.get_bool("killer_rappel"),
            victim_rappel: rec.get_bool("victim_rappel"),
            traded: rec.get_bool("traded"),
            delay: rec.get_f64("delay"),
            source_file: rec.source_file.clone(),
            source_row: rec.row_number,
        });
    }

    for rec in &rounds_records {
        let round_number = rec
            .get_i64("round")
            .and_then(|number| u32::try_from(number).ok());
        let round_id = rec
            .get("round_id")
            .map(str::to_string)
            .or_else(|| round_number.map(|number| format!("round-{number:02}")));
        let Some(round_id) = round_id else {
            continue;
        };
        let metadata = round_metadata.entry(round_id).or_default();
        if metadata.round_number.is_none() {
            metadata.round_number = round_number;
        }
        if metadata.mode.is_none() {
            metadata.mode = rec.get("mode").map(str::to_string);
        }
        if metadata.action_phase_duration.is_none() {
            metadata.action_phase_duration = rec.get_f64("action_seconds");
        }
        if metadata.plant_timestamp.is_none() {
            metadata.plant_timestamp = rec.get_f64("plant_t");
        }
        if metadata.plant_clock.is_none() {
            metadata.plant_clock = rec.get("plant_clock").map(str::to_string);
        }
        if mode.is_none() {
            mode = metadata.mode.clone();
        }
    }

    // 6. Validate sequential health transitions against damage events
    let health_discrepancies = validate_health_transitions(&health_records, &damage_events);
    annotate_health_validation(&health_records, &mut damage_events);

    // 7. Compute per-player stats
    let mut player_stats: Vec<PlayerStats> = Vec::new();
    for (pid, p) in &players {
        let kills = kill_events
            .iter()
            .filter(|k| k.killer_id.as_deref() == Some(pid.as_str()))
            .count();
        let deaths = kill_events.iter().filter(|k| k.victim_id == *pid).count();
        let headshots = kill_events
            .iter()
            .filter(|k| k.killer_id.as_deref() == Some(pid.as_str()) && k.inferred_headshot)
            .count();
        let headshot_percentage = if kills > 0 {
            Some((headshots as f64 / kills as f64) * 100.0)
        } else {
            None
        };
        let damage_dealt: f64 = damage_events
            .iter()
            .filter(|d| d.attacker_id.as_deref() == Some(pid.as_str()))
            .filter_map(|d| d.damage)
            .sum();
        let damage_received: f64 = damage_events
            .iter()
            .filter(|d| d.victim_id == *pid)
            .filter_map(|d| d.damage)
            .sum();
        let rounds_played = p.rounds_played.len().max(1);

        player_stats.push(PlayerStats {
            match_id: match_id.clone(),
            player_id: pid.clone(),
            player_name: p.display_name.clone(),
            team: p.team.clone(),
            rounds_played,
            kills,
            deaths,
            assists: None,
            headshots,
            headshot_percentage,
            damage_dealt,
            damage_received,
            average_damage_per_round: Some(damage_dealt / rounds_played as f64),
            average_kills_per_round: Some(kills as f64 / rounds_played as f64),
            first_kills: None,
            first_deaths: None,
            plants: None,
            defuses: None,
            revives: None,
            unknown_events: 0,
        });
    }

    // 8. Round summaries
    let rounds: Vec<RoundSummary> = discovered
        .rounds
        .iter()
        .map(|r| {
            let metadata = round_metadata.get(r);
            RoundSummary {
                match_id: match_id.clone(),
                round_id: r.clone(),
                round_number: metadata.and_then(|value| value.round_number),
                mode: metadata.and_then(|value| value.mode.clone()),
                preparation_phase_duration: metadata
                    .and_then(|value| value.preparation_phase_duration),
                action_phase_duration: metadata.and_then(|value| value.action_phase_duration),
                end_phase_duration: metadata.and_then(|value| value.end_phase_duration),
                plant_timestamp: metadata.and_then(|value| value.plant_timestamp),
                plant_clock: metadata.and_then(|value| value.plant_clock.clone()),
                map: map.clone(),
                game_version: game_version.clone(),
                season: season.clone(),
                damage_events: damage_events.iter().filter(|d| d.round_id == *r).count(),
                kills: kill_events.iter().filter(|k| k.round_id == *r).count(),
                players_count: players
                    .values()
                    .filter(|p| p.rounds_played.contains(r))
                    .count(),
            }
        })
        .collect();

    let missing_player_identities = players
        .values()
        .filter(|p| p.display_name == "Unknown")
        .count();
    let unknown_hit_regions = damage_events
        .iter()
        .filter(|d| {
            d.hit_region
                .as_deref()
                .map(|r| !KNOWN_HIT_REGIONS.contains(&r.to_lowercase().as_str()))
                .unwrap_or(false)
        })
        .count();
    let unattributed_wounds = damage_events
        .iter()
        .filter(|d| d.attacker_id.is_none())
        .count();
    let inferred_headshots = damage_events.iter().filter(|d| d.inferred_headshot).count()
        + kill_events.iter().filter(|k| k.inferred_headshot).count();

    let validation = ValidationReport {
        match_id: match_id.clone(),
        discovered_rounds: discovered.rounds.len(),
        discovered_players: players.len(),
        parsed_files,
        parsed_records,
        malformed_records,
        missing_player_identities,
        unknown_hit_regions,
        unattributed_wounds,
        inferred_headshots,
        duplicate_candidates,
        health_discrepancies: health_discrepancies.len(),
        missing_source_files: 0,
        exporter_warnings,
        season_warnings,
    };

    MatchAnalysis {
        match_id,
        recorded_by_player,
        team_names,
        mode,
        game_version,
        season,
        map,
        players,
        rounds,
        damage_events,
        kill_events,
        health_records,
        health_discrepancies,
        player_stats,
        events,
        actions,
        blasts,
        other_datasets,
        raw_json,
        validation,
    }
}

pub fn validate_health_transitions(
    health_records: &[HealthRecord],
    damage_events: &[CanonicalDamageEvent],
) -> Vec<HealthDiscrepancy> {
    let mut by_player_round: HashMap<(&str, &str), Vec<&HealthRecord>> = HashMap::new();
    for h in health_records {
        by_player_round
            .entry((&h.round_id, &h.player_id))
            .or_default()
            .push(h);
    }

    let mut discrepancies = Vec::new();
    for ((round_id, player_id), mut recs) in by_player_round {
        recs.sort_by(|a, b| {
            a.timestamp
                .partial_cmp(&b.timestamp)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for win in recs.windows(2) {
            let (Some(prev), Some(curr)) = (win[0].health, win[1].health) else {
                continue;
            };
            if curr < prev {
                let lost = prev - curr;
                let ts = win[1].timestamp;
                let matching_dmg = damage_events.iter().find(|d| {
                    d.round_id == round_id
                        && d.victim_id == player_id
                        && match (d.timestamp, ts) {
                            (Some(t1), Some(t2)) => (t1 - t2).abs() < 0.25,
                            _ => false,
                        }
                });
                if let Some(dmg_ev) = matching_dmg {
                    if let Some(dmg) = dmg_ev.damage {
                        if (dmg - lost).abs() > 0.01 {
                            discrepancies.push(HealthDiscrepancy {
                                round_id: round_id.to_string(),
                                player_id: player_id.to_string(),
                                timestamp: ts,
                                previous_health: prev,
                                current_health: curr,
                                health_lost: lost,
                                wound_damage: Some(dmg),
                                note: format!(
                                    "Health lost ({}) differs from recorded damage ({})",
                                    lost, dmg
                                ),
                            });
                        }
                    }
                }
            }
        }
    }
    discrepancies
}

fn make_relative_path(root: &std::path::Path, file_path: &str) -> String {
    let p = std::path::Path::new(file_path);
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

fn annotate_health_validation(
    health_records: &[HealthRecord],
    damage_events: &mut [CanonicalDamageEvent],
) {
    let mut by_player_round: HashMap<(&str, &str), Vec<&HealthRecord>> = HashMap::new();
    for h in health_records {
        by_player_round
            .entry((&h.round_id, &h.player_id))
            .or_default()
            .push(h);
    }
    for recs in by_player_round.values_mut() {
        recs.sort_by(|a, b| {
            a.timestamp
                .partial_cmp(&b.timestamp)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    for ev in damage_events.iter_mut() {
        let Some(recs) = by_player_round.get(&(ev.round_id.as_str(), ev.victim_id.as_str())) else {
            continue;
        };
        let (Some(ev_ts), Some(ev_dmg)) = (ev.timestamp, ev.damage) else {
            continue;
        };
        for win in recs.windows(2) {
            let (Some(prev), Some(curr), Some(t_curr)) =
                (win[0].health, win[1].health, win[1].timestamp)
            else {
                continue;
            };
            if curr < prev && (t_curr - ev_ts).abs() < 0.25 {
                let lost = prev - curr;
                ev.health_validation = if (lost - ev_dmg).abs() <= 0.01 {
                    "matched".to_string()
                } else {
                    "mismatch".to_string()
                };
                break;
            }
        }
    }
}

fn hash_event_id(key: &str, row: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    hasher.update(row.to_le_bytes());
    let res = hasher.finalize();
    format!("{:x}", res)[..16].to_string()
}
