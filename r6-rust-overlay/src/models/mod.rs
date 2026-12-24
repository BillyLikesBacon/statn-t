use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Flexible raw CSV record that preserves all columns, including unknown ones.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawRecord {
    pub source_file: String,
    pub row_number: usize,
    pub fields: HashMap<String, String>,
}

impl RawRecord {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .get(key)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(|v| v.parse::<f64>().ok())
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(|v| v.parse::<i64>().ok())
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(|v| match v.to_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerRoundMetadata {
    pub team: Option<String>,
    pub side: Option<String>,
    pub operator: Option<String>,
    pub portrait_id: Option<String>,
    pub primary_weapon_id: Option<String>,
    pub primary_weapon: Option<String>,
    pub secondary_weapon_id: Option<String>,
    pub secondary_weapon: Option<String>,
    pub primary_gadget_id: Option<String>,
    pub primary_gadget: Option<String>,
    pub secondary_gadget_id: Option<String>,
    pub secondary_gadget: Option<String>,
    pub gadget_weapon_id: Option<String>,
    pub gadget_weapon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerIdentity {
    pub match_id: String,
    pub player_id: String,
    pub display_name: String,
    pub profile_id: Option<String>,
    pub account_id: Option<String>,
    pub team: Option<String>,
    pub side: Option<String>,
    pub operators_by_round: HashMap<String, String>,
    #[serde(default)]
    pub round_metadata_by_round: HashMap<String, PlayerRoundMetadata>,
    pub rounds_played: Vec<String>,
    pub source_files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributionConfidence {
    Observed,
    Probable,
    Inferred,
    Unknown,
}

impl AttributionConfidence {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Probable => "probable",
            Self::Inferred => "inferred",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalDamageEvent {
    pub event_id: String,
    pub match_id: String,
    pub round_id: String,
    pub timestamp: Option<f64>,
    pub round_clock: Option<String>,
    pub attacker_id: Option<String>,
    pub attacker_name: Option<String>,
    pub victim_id: String,
    pub victim_name: Option<String>,
    pub weapon: Option<String>,
    pub damage: Option<f64>,
    pub damage_score_contribution: f64,
    pub health_after_hit: Option<f64>,
    pub lethal: Option<bool>,
    pub hit_zone: Option<String>,
    pub hit_region: Option<String>,
    pub hit_side: Option<String>,
    pub damage_class: Option<String>,
    pub cause: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub inferred_headshot: bool,
    pub attribution_confidence: AttributionConfidence,
    pub attribution_method: String,
    pub health_validation: String,
    pub deduplication_status: String,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalKillEvent {
    pub match_id: String,
    pub round_id: String,
    pub timestamp: Option<f64>,
    pub round_clock: Option<String>,
    pub killer_id: Option<String>,
    pub killer_name: Option<String>,
    pub victim_id: String,
    pub victim_name: Option<String>,
    pub credited_to: Option<String>,
    pub weapon: Option<String>,
    #[serde(default)]
    pub damage: Option<f64>,
    #[serde(default)]
    pub weapon_slot: Option<String>,
    pub kill_type: Option<String>,
    pub headshot: Option<bool>,
    #[serde(default)]
    pub lethal: Option<bool>,
    pub inferred_headshot: bool,
    #[serde(default)]
    pub exporter_confidence: Option<String>,
    #[serde(default)]
    pub attribution_method: Option<String>,
    #[serde(default)]
    pub killer_operator: Option<String>,
    #[serde(default)]
    pub victim_operator: Option<String>,
    #[serde(default)]
    pub distance: Option<f64>,
    #[serde(default)]
    pub killer_x: Option<f64>,
    #[serde(default)]
    pub killer_y: Option<f64>,
    #[serde(default)]
    pub killer_z: Option<f64>,
    #[serde(default)]
    pub victim_x: Option<f64>,
    #[serde(default)]
    pub victim_y: Option<f64>,
    #[serde(default)]
    pub victim_z: Option<f64>,
    #[serde(default)]
    pub killer_room: Option<String>,
    #[serde(default)]
    pub victim_room: Option<String>,
    #[serde(default)]
    pub hit_zone: Option<String>,
    pub hit_region: Option<String>,
    #[serde(default)]
    pub hit_side: Option<String>,
    #[serde(default)]
    pub damage_class: Option<String>,
    #[serde(default)]
    pub cause: Option<String>,
    #[serde(default)]
    pub killer_rappel: Option<bool>,
    #[serde(default)]
    pub victim_rappel: Option<bool>,
    #[serde(default)]
    pub traded: Option<bool>,
    #[serde(default)]
    pub delay: Option<f64>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayEvent {
    pub round_id: Option<String>,
    pub timestamp: Option<f64>,
    pub round_clock: Option<String>,
    pub event_type: Option<String>,
    pub player_id: Option<String>,
    pub target_id: Option<String>,
    pub detail: Option<String>,
    pub weapon: Option<String>,
    pub weapon_id: Option<String>,
    pub headshot: Option<bool>,
    pub confidence: Option<String>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayAction {
    pub round_id: Option<String>,
    pub timestamp: Option<f64>,
    pub player_id: Option<String>,
    pub action: Option<String>,
    pub phase: Option<String>,
    pub item_id: Option<String>,
    pub item: Option<String>,
    pub ability_ammo: Option<String>,
    pub ability_charge: Option<String>,
    pub tablet: Option<String>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayBlast {
    pub round_id: Option<String>,
    pub timestamp: Option<f64>,
    pub effect: Option<String>,
    pub gadget: Option<String>,
    pub destroys: Option<String>,
    pub player_id: Option<String>,
    pub player_by: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub surface: Option<String>,
    pub hits: Option<String>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthRecord {
    pub match_id: String,
    pub round_id: String,
    pub timestamp: Option<f64>,
    pub player_id: String,
    pub health: Option<f64>,
    pub max_health: Option<f64>,
    pub state: Option<String>,
    pub cause: Option<String>,
    pub by: Option<String>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthDiscrepancy {
    pub round_id: String,
    pub player_id: String,
    pub timestamp: Option<f64>,
    pub previous_health: f64,
    pub current_health: f64,
    pub health_lost: f64,
    pub wound_damage: Option<f64>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerStats {
    pub match_id: String,
    pub player_id: String,
    pub player_name: String,
    pub team: Option<String>,
    pub rounds_played: usize,
    pub kills: usize,
    pub deaths: usize,
    pub assists: Option<usize>,
    pub headshots: usize,
    pub headshot_percentage: Option<f64>,
    pub damage_dealt: f64,
    pub damage_received: f64,
    pub average_damage_per_round: Option<f64>,
    pub average_kills_per_round: Option<f64>,
    pub first_kills: Option<usize>,
    pub first_deaths: Option<usize>,
    pub plants: Option<usize>,
    pub defuses: Option<usize>,
    pub revives: Option<usize>,
    pub unknown_events: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundSummary {
    pub match_id: String,
    pub round_id: String,
    #[serde(default)]
    pub round_number: Option<u32>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub preparation_phase_duration: Option<f64>,
    #[serde(default)]
    pub action_phase_duration: Option<f64>,
    #[serde(default)]
    pub end_phase_duration: Option<f64>,
    #[serde(default)]
    pub plant_timestamp: Option<f64>,
    #[serde(default)]
    pub plant_clock: Option<String>,
    pub map: Option<String>,
    pub game_version: Option<String>,
    pub season: Option<String>,
    pub damage_events: usize,
    pub kills: usize,
    pub players_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub match_id: String,
    pub discovered_rounds: usize,
    pub discovered_players: usize,
    pub parsed_files: usize,
    pub parsed_records: usize,
    pub malformed_records: usize,
    pub missing_player_identities: usize,
    pub unknown_hit_regions: usize,
    pub unattributed_wounds: usize,
    pub inferred_headshots: usize,
    pub duplicate_candidates: usize,
    pub health_discrepancies: usize,
    pub missing_source_files: usize,
    pub exporter_warnings: Vec<String>,
    pub season_warnings: Vec<String>,
}
