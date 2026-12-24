use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub type HitCounts = BTreeMap<HitLocation, u32>;

#[derive(Clone, Debug, Deserialize, Ord, PartialOrd, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HitLocation {
    Head,
    Torso,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchReport {
    pub match_id: String,
    pub map_name: Option<String>,
    pub mode: Option<String>,
    #[serde(default)]
    pub game_version: Option<String>,
    #[serde(default)]
    pub season: Option<String>,
    pub data_source: String,
    pub current_round_id: String,
    pub local_player_id: Option<String>,
    pub local_player: Option<String>,
    #[serde(default)]
    pub team_names: Option<Vec<String>>,
    #[serde(default)]
    pub player_round_metadata: Vec<PlayerRoundMetadataReport>,
    pub teams: Vec<TeamReport>,
    #[serde(default)]
    pub round_teams: Vec<RoundTeamsReport>,
    pub rounds: Vec<RoundReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundTeamsReport {
    pub round_id: String,
    pub teams: Vec<TeamReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRoundMetadataReport {
    pub round_id: String,
    pub player_id: String,
    #[serde(default)]
    pub player_name: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamReport {
    pub id: Option<String>,
    pub label: Option<String>,
    pub color: Option<String>,
    #[serde(default)]
    pub team_name: Option<String>,
    pub players: Vec<PlayerReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerReport {
    pub id: String,
    pub name: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
    pub operator: Option<String>,
    pub operator_name: Option<String>,
    pub dealt: Option<f64>,
    pub taken: Option<f64>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub avg: Option<f64>,
    #[serde(default)]
    pub health: Option<f64>,
    #[serde(default)]
    pub health_state: Option<String>,
    pub hits: HitCounts,
    pub damage_types: Vec<String>,
    #[serde(default)]
    pub outgoing_damage: Vec<DamageBreakdown>,
    #[serde(default)]
    pub incoming_damage: Vec<DamageBreakdown>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundReport {
    pub id: String,
    pub number: Option<u32>,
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
    #[serde(default)]
    pub health_records: Vec<RoundHealthRecord>,
    #[serde(default)]
    pub replay_events: Vec<ReplayEventReport>,
    #[serde(default)]
    pub kills: Vec<ReplayKillReport>,
    #[serde(default)]
    pub actions: Vec<ReplayActionReport>,
    #[serde(default)]
    pub blasts: Vec<ReplayBlastReport>,
    pub fights: Vec<FightReport>,
    pub timeline: Vec<TimelineEvent>,
    pub gadgets: Vec<GadgetReport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundHealthRecord {
    pub player_id: String,
    pub timestamp: Option<f64>,
    pub health: Option<f64>,
    pub max_health: Option<f64>,
    pub state: Option<String>,
    pub cause: Option<String>,
    pub by: Option<String>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayEventReport {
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayKillReport {
    pub timestamp: Option<f64>,
    pub round_clock: Option<String>,
    pub killer_id: Option<String>,
    pub killer_name: Option<String>,
    pub victim_id: String,
    pub victim_name: Option<String>,
    pub credited_to: Option<String>,
    pub weapon: Option<String>,
    #[serde(default)]
    pub weapon_id: Option<String>,
    pub damage: Option<f64>,
    pub weapon_slot: Option<String>,
    pub kill_type: Option<String>,
    pub headshot: Option<bool>,
    pub lethal: Option<bool>,
    pub inferred_headshot: bool,
    pub exporter_confidence: Option<String>,
    pub attribution_method: Option<String>,
    pub killer_operator: Option<String>,
    pub victim_operator: Option<String>,
    pub distance: Option<f64>,
    pub killer_x: Option<f64>,
    pub killer_y: Option<f64>,
    pub killer_z: Option<f64>,
    pub victim_x: Option<f64>,
    pub victim_y: Option<f64>,
    pub victim_z: Option<f64>,
    pub killer_room: Option<String>,
    pub victim_room: Option<String>,
    pub hit_zone: Option<String>,
    pub hit_region: Option<String>,
    pub hit_side: Option<String>,
    pub damage_class: Option<String>,
    pub cause: Option<String>,
    pub killer_rappel: Option<bool>,
    pub victim_rappel: Option<bool>,
    pub traded: Option<bool>,
    pub delay: Option<f64>,
    pub source_file: String,
    pub source_row: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayActionReport {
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayBlastReport {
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FightReport {
    pub id: String,
    #[serde(default)]
    pub opponent_id: Option<String>,
    pub opponent: Option<String>,
    pub operator: Option<String>,
    pub operator_name: Option<String>,
    pub weapon: Option<String>,
    pub weapon_id: Option<String>,
    pub outgoing: Option<f64>,
    pub incoming: Option<f64>,
    pub outgoing_hits: HitCounts,
    pub incoming_hits: HitCounts,
    pub outgoing_lethal: Option<HitLocation>,
    pub incoming_lethal: Option<HitLocation>,
    pub first_hit: Option<String>,
    pub hit_back: Option<String>,
    pub length: Option<String>,
    #[serde(default)]
    pub first_hit_timestamp: Option<f64>,
    #[serde(default)]
    pub hit_back_timestamp: Option<f64>,
    #[serde(default)]
    pub length_seconds: Option<f64>,
    #[serde(default)]
    pub survival_health: Option<f64>,
    pub your_hp: Vec<f64>,
    pub enemy_hp: Vec<f64>,
    pub outgoing_damage: Vec<DamageBreakdown>,
    pub incoming_damage: Vec<DamageBreakdown>,
    pub damage_types: Vec<String>,
    pub won: Option<bool>,
    #[serde(default)]
    pub outcome: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DamageBreakdown {
    pub amount: Option<f64>,
    pub hits: u32,
    pub source: Option<String>,
    pub source_id: Option<String>,
    #[serde(default)]
    pub source_icon_id: Option<String>,
    pub source_kind: Option<String>,
    pub range: Option<String>,
    pub height: Option<String>,
    pub lethal: Option<bool>,
    pub damage_type: Option<String>,
    #[serde(default)]
    pub damage_class: Option<String>,
    pub hit_locations: HitCounts,
    #[serde(default)]
    pub event_id: Option<String>,
    #[serde(default)]
    pub round_id: Option<String>,
    #[serde(default)]
    pub damage_score_contribution: Option<f64>,
    #[serde(default)]
    pub timestamp: Option<f64>,
    #[serde(default)]
    pub round_clock: Option<String>,
    #[serde(default)]
    pub hit_zone: Option<String>,
    #[serde(default)]
    pub hit_region: Option<String>,
    #[serde(default)]
    pub hit_side: Option<String>,
    #[serde(default)]
    pub cause: Option<String>,
    #[serde(default)]
    pub attribution_confidence: Option<String>,
    #[serde(default)]
    pub attribution_method: Option<String>,
    #[serde(default)]
    pub deduplication_status: Option<String>,
    #[serde(default)]
    pub health_after_hit: Option<f64>,
    #[serde(default)]
    pub health_validation: Option<String>,
    #[serde(default)]
    pub inferred_headshot: bool,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub z: Option<f64>,
    #[serde(default)]
    pub attacker_id: Option<String>,
    #[serde(default)]
    pub victim_id: Option<String>,
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default)]
    pub source_row: Option<usize>,
    #[serde(default)]
    pub weapon_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub key: String,
    pub row: String,
    pub x: Option<f64>,
    pub kind: String,
    pub team: Option<String>,
    pub label: String,
    pub actor: Option<String>,
    pub target: Option<String>,
    pub clock: Option<String>,
    pub damage: Option<f64>,
    pub room: Option<String>,
    #[serde(default)]
    pub timestamp: Option<f64>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub weapon: Option<String>,
    #[serde(default)]
    pub weapon_id: Option<String>,
    #[serde(default)]
    pub hit_region: Option<String>,
    #[serde(default)]
    pub hit_side: Option<String>,
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default)]
    pub source_row: Option<usize>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub confidence: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GadgetReport {
    pub id: String,
    pub team: Option<String>,
    pub name: Option<String>,
    pub room: Option<String>,
    pub floor: Option<String>,
    pub owner: Option<String>,
    pub damage: Option<f64>,
    pub clock: Option<String>,
    pub glyph: Option<String>,
    pub marker: String,
    pub lethal: Option<bool>,
    #[serde(default)]
    pub activity: Option<String>,
    #[serde(default)]
    pub event_type: Option<String>,
    #[serde(default)]
    pub actor_id: Option<String>,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub timestamp: Option<f64>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default)]
    pub source_row: Option<usize>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundSelection {
    pub round_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportStatus {
    pub status: ReportStatusKind,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportStatusKind {
    Initializing,
    Watching,
    Processing,
    Available,
    Failed,
}
