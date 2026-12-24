use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::models::{
    MatchReport, PlayerRoundMetadataReport, ReportStatus, ReportStatusKind, RoundReport,
    RoundTeamsReport, TeamReport,
};

struct StoredMatch {
    report: MatchReport,
    teams_by_round: BTreeMap<String, Vec<TeamReport>>,
    order_ms: i64,
    sequence: u64,
}

struct RuntimeState {
    matches: BTreeMap<String, StoredMatch>,
    selected_match_id: Option<String>,
    next_sequence: u64,
    status: ReportStatus,
}

pub struct AppState {
    runtime: Mutex<RuntimeState>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            runtime: Mutex::new(RuntimeState {
                matches: BTreeMap::new(),
                selected_match_id: None,
                next_sequence: 0,
                status: ReportStatus {
                    status: ReportStatusKind::Initializing,
                    message: None,
                },
            }),
        }
    }

    pub fn snapshot(&self) -> Result<Option<MatchReport>, String> {
        let runtime = self.lock()?;
        Ok(runtime
            .selected_match_id
            .as_ref()
            .and_then(|id| runtime.matches.get(id))
            .map(|stored| stored.report.clone()))
    }

    pub fn status(&self) -> Result<ReportStatus, String> {
        self.lock().map(|runtime| runtime.status.clone())
    }

    pub fn has_report(&self) -> Result<bool, String> {
        self.lock()
            .map(|runtime| runtime.selected_match_id.is_some())
    }

    pub fn set_status(
        &self,
        status: ReportStatusKind,
        message: Option<String>,
    ) -> Result<ReportStatus, String> {
        let mut runtime = self.lock()?;
        runtime.status = ReportStatus { status, message };
        Ok(runtime.status.clone())
    }

    pub fn merge_report(
        &self,
        incoming: MatchReport,
        order_ms: i64,
    ) -> Result<Option<MatchReport>, String> {
        let mut runtime = self.lock()?;
        if incoming.rounds.is_empty()
            || !incoming
                .rounds
                .iter()
                .any(|round| round.id == incoming.current_round_id)
        {
            return Err("Cannot store a match report without its selected round.".to_string());
        }

        runtime.next_sequence += 1;
        let sequence = runtime.next_sequence;
        let match_id = incoming.match_id.clone();
        let candidate_order = {
            let stored = runtime
                .matches
                .entry(match_id.clone())
                .or_insert_with(|| StoredMatch {
                    report: incoming.clone(),
                    teams_by_round: BTreeMap::new(),
                    order_ms,
                    sequence,
                });

            merge_report_data(stored, incoming);
            stored.order_ms = stored.order_ms.max(order_ms);
            stored.sequence = sequence;
            (stored.order_ms, stored.sequence)
        };

        let should_select = match runtime.selected_match_id.as_ref() {
            None => true,
            Some(selected_id) if selected_id == &match_id => true,
            Some(selected_id) => runtime
                .matches
                .get(selected_id)
                .map(|selected| candidate_order > (selected.order_ms, selected.sequence))
                .unwrap_or(true),
        };
        if should_select {
            runtime.selected_match_id = Some(match_id);
        }

        Ok(runtime
            .selected_match_id
            .as_ref()
            .and_then(|id| runtime.matches.get(id))
            .map(|stored| stored.report.clone()))
    }

    pub fn select_round(&self, round_id: &str) -> Result<(MatchReport, RoundReport), String> {
        let mut runtime = self.lock()?;
        let match_id = runtime
            .selected_match_id
            .clone()
            .ok_or_else(|| "No replay report is available.".to_string())?;
        let stored = runtime
            .matches
            .get_mut(&match_id)
            .ok_or_else(|| "Selected match report is unavailable.".to_string())?;
        let selected_round = stored
            .report
            .rounds
            .iter()
            .find(|round| round.id == round_id)
            .cloned()
            .ok_or_else(|| format!("Unknown round identifier: {round_id}"))?;

        stored.report.current_round_id = round_id.to_string();
        if let Some(teams) = stored.teams_by_round.get(round_id) {
            stored.report.teams = teams.clone();
        }
        Ok((stored.report.clone(), selected_round))
    }

    pub fn update_round(&self, updated_round: RoundReport) -> Result<(), String> {
        let mut runtime = self.lock()?;
        let match_id = runtime
            .selected_match_id
            .clone()
            .ok_or_else(|| "No replay report is available.".to_string())?;
        let stored = runtime
            .matches
            .get_mut(&match_id)
            .ok_or_else(|| "Selected match report is unavailable.".to_string())?;
        let round = stored
            .report
            .rounds
            .iter_mut()
            .find(|round| round.id == updated_round.id)
            .ok_or_else(|| format!("Unknown round identifier: {}", updated_round.id))?;
        *round = updated_round;
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, RuntimeState>, String> {
        self.runtime
            .lock()
            .map_err(|error| format!("Replay runtime state is unavailable: {error}"))
    }
}

fn merge_report_data(stored: &mut StoredMatch, mut incoming: MatchReport) {
    let previous_current_round_id = stored.report.current_round_id.clone();
    let previous_latest_order = stored.report.rounds.iter().map(round_order).max();
    let existing_round_ids: std::collections::BTreeSet<String> = stored
        .report
        .rounds
        .iter()
        .map(|round| round.id.clone())
        .collect();
    let incoming_new_latest_order = incoming
        .rounds
        .iter()
        .filter(|round| !existing_round_ids.contains(&round.id))
        .map(round_order)
        .max();
    let select_latest_round = incoming_new_latest_order
        .as_ref()
        .map(|incoming_order| {
            previous_latest_order
                .as_ref()
                .map(|previous_order| incoming_order > previous_order)
                .unwrap_or(true)
        })
        .unwrap_or(false);

    merge_optional(&mut stored.report.map_name, incoming.map_name.take());
    merge_optional(&mut stored.report.mode, incoming.mode.take());
    merge_optional(
        &mut stored.report.game_version,
        incoming.game_version.take(),
    );
    merge_optional(&mut stored.report.season, incoming.season.take());
    merge_optional(
        &mut stored.report.local_player_id,
        incoming.local_player_id.take(),
    );
    merge_optional(
        &mut stored.report.local_player,
        incoming.local_player.take(),
    );
    merge_optional(&mut stored.report.team_names, incoming.team_names.take());
    if !incoming.data_source.is_empty() {
        stored.report.data_source = incoming.data_source;
    }

    for mut metadata in incoming.player_round_metadata {
        match stored
            .report
            .player_round_metadata
            .iter_mut()
            .find(|existing| {
                existing.round_id == metadata.round_id && existing.player_id == metadata.player_id
            }) {
            Some(existing) => merge_player_metadata(existing, &mut metadata),
            None => stored.report.player_round_metadata.push(metadata),
        }
    }

    for round in incoming.rounds {
        match stored
            .report
            .rounds
            .iter_mut()
            .find(|existing| existing.id == round.id)
        {
            Some(existing) => *existing = round,
            None => stored.report.rounds.push(round),
        }
    }
    stored.report.rounds.sort_by_key(round_order);

    for round_teams in incoming.round_teams {
        stored
            .teams_by_round
            .insert(round_teams.round_id, round_teams.teams);
    }
    stored
        .teams_by_round
        .insert(incoming.current_round_id.clone(), incoming.teams);

    let latest_round = stored
        .report
        .rounds
        .iter()
        .max_by_key(|round| round_order(round))
        .map(|round| round.id.clone());
    if select_latest_round
        || !stored
            .report
            .rounds
            .iter()
            .any(|round| round.id == previous_current_round_id)
    {
        if let Some(round_id) = latest_round {
            stored.report.current_round_id = round_id;
        }
    } else {
        stored.report.current_round_id = previous_current_round_id;
    }
    if let Some(teams) = stored.teams_by_round.get(&stored.report.current_round_id) {
        stored.report.teams = teams.clone();
    }
    stored.report.round_teams = stored
        .teams_by_round
        .iter()
        .map(|(round_id, teams)| RoundTeamsReport {
            round_id: round_id.clone(),
            teams: teams.clone(),
        })
        .collect();
}

fn merge_player_metadata(
    existing: &mut PlayerRoundMetadataReport,
    incoming: &mut PlayerRoundMetadataReport,
) {
    merge_optional(&mut existing.player_name, incoming.player_name.take());
    merge_optional(&mut existing.profile_id, incoming.profile_id.take());
    merge_optional(&mut existing.account_id, incoming.account_id.take());
    merge_optional(&mut existing.team, incoming.team.take());
    merge_optional(&mut existing.side, incoming.side.take());
    merge_optional(&mut existing.operator, incoming.operator.take());
    merge_optional(&mut existing.portrait_id, incoming.portrait_id.take());
    merge_optional(
        &mut existing.primary_weapon_id,
        incoming.primary_weapon_id.take(),
    );
    merge_optional(&mut existing.primary_weapon, incoming.primary_weapon.take());
    merge_optional(
        &mut existing.secondary_weapon_id,
        incoming.secondary_weapon_id.take(),
    );
    merge_optional(
        &mut existing.secondary_weapon,
        incoming.secondary_weapon.take(),
    );
    merge_optional(
        &mut existing.primary_gadget_id,
        incoming.primary_gadget_id.take(),
    );
    merge_optional(&mut existing.primary_gadget, incoming.primary_gadget.take());
    merge_optional(
        &mut existing.secondary_gadget_id,
        incoming.secondary_gadget_id.take(),
    );
    merge_optional(
        &mut existing.secondary_gadget,
        incoming.secondary_gadget.take(),
    );
    merge_optional(
        &mut existing.gadget_weapon_id,
        incoming.gadget_weapon_id.take(),
    );
    merge_optional(&mut existing.gadget_weapon, incoming.gadget_weapon.take());
}

fn merge_optional<T>(target: &mut Option<T>, incoming: Option<T>) {
    if incoming.is_some() {
        *target = incoming;
    }
}

fn round_order(round: &RoundReport) -> (u32, String) {
    let number = round.number.unwrap_or_else(|| {
        round
            .id
            .rsplit_once('-')
            .and_then(|(_, suffix)| suffix.parse().ok())
            .unwrap_or_default()
    });
    (number, round.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FightReport, TimelineEvent};

    fn make_report(match_id: &str, round_id: &str, number: u32) -> MatchReport {
        let round = RoundReport {
            id: round_id.to_string(),
            number: Some(number),
            mode: None,
            preparation_phase_duration: None,
            action_phase_duration: None,
            end_phase_duration: None,
            plant_timestamp: None,
            plant_clock: None,
            health_records: Vec::new(),
            replay_events: Vec::new(),
            kills: Vec::new(),
            actions: Vec::new(),
            blasts: Vec::new(),
            fights: Vec::<FightReport>::new(),
            timeline: Vec::<TimelineEvent>::new(),
            gadgets: Vec::new(),
        };
        MatchReport {
            match_id: match_id.to_string(),
            map_name: None,
            mode: None,
            game_version: None,
            season: None,
            data_source: "replay_export".to_string(),
            current_round_id: round_id.to_string(),
            local_player_id: None,
            local_player: None,
            team_names: None,
            player_round_metadata: Vec::new(),
            teams: Vec::new(),
            round_teams: vec![RoundTeamsReport {
                round_id: round_id.to_string(),
                teams: Vec::new(),
            }],
            rounds: vec![round],
        }
    }

    #[test]
    fn newly_processed_rounds_merge_without_replacing_prior_rounds() {
        let state = AppState::new();
        state
            .merge_report(make_report("match-a", "round-1", 1), 100)
            .expect("first round");
        let merged = state
            .merge_report(make_report("match-a", "round-2", 2), 200)
            .expect("second round")
            .expect("selected match exists");

        assert_eq!(merged.rounds.len(), 2);
        assert_eq!(merged.current_round_id, "round-2");
    }

    #[test]
    fn an_older_match_is_kept_but_does_not_replace_the_newer_selection() {
        let state = AppState::new();
        state
            .merge_report(make_report("newer", "round-2", 2), 200)
            .expect("newer match");
        let visible = state
            .merge_report(make_report("older", "round-1", 1), 100)
            .expect("late older match")
            .expect("newer report remains selected");

        assert_eq!(visible.match_id, "newer");
        assert_eq!(state.lock().expect("state lock").matches.len(), 2);
    }

    #[test]
    fn same_round_is_replaced_instead_of_duplicated() {
        let state = AppState::new();
        state
            .merge_report(make_report("match-a", "round-1", 1), 100)
            .expect("first report");
        let merged = state
            .merge_report(make_report("match-a", "round-1", 1), 110)
            .expect("updated report")
            .expect("selected match exists");

        assert_eq!(merged.rounds.len(), 1);
    }

    #[test]
    fn selected_round_is_preserved_until_a_newer_round_arrives() {
        let state = AppState::new();
        state
            .merge_report(make_report("match-a", "round-1", 1), 100)
            .expect("first round");
        state
            .merge_report(make_report("match-a", "round-2", 2), 200)
            .expect("second round");
        state.select_round("round-1").expect("select earlier round");

        let duplicate = state
            .merge_report(make_report("match-a", "round-2", 2), 210)
            .expect("duplicate round")
            .expect("selected match exists");
        assert_eq!(duplicate.current_round_id, "round-1");

        let latest = state
            .merge_report(make_report("match-a", "round-3", 3), 300)
            .expect("new round")
            .expect("selected match exists");
        assert_eq!(latest.current_round_id, "round-3");
    }

    #[test]
    fn processing_failure_does_not_clear_the_last_report() {
        let state = AppState::new();
        state
            .merge_report(make_report("match-a", "round-1", 1), 100)
            .expect("report");
        state
            .set_status(
                ReportStatusKind::Failed,
                Some("processing error".to_string()),
            )
            .expect("status");

        assert_eq!(
            state
                .snapshot()
                .expect("snapshot")
                .expect("report")
                .match_id,
            "match-a"
        );
        assert_eq!(
            state.status().expect("status").status,
            ReportStatusKind::Failed
        );
    }

    #[test]
    fn selecting_round_changes_report_selection_and_round_teams() {
        let state = AppState::new();
        let mut report = make_report("match-a", "round-1", 1);
        report.rounds.push(RoundReport {
            id: "round-2".to_string(),
            number: Some(2),
            mode: None,
            preparation_phase_duration: None,
            action_phase_duration: None,
            end_phase_duration: None,
            plant_timestamp: None,
            plant_clock: None,
            health_records: Vec::new(),
            replay_events: Vec::new(),
            kills: Vec::new(),
            actions: Vec::new(),
            blasts: Vec::new(),
            fights: Vec::new(),
            timeline: Vec::new(),
            gadgets: Vec::new(),
        });
        report.round_teams.push(RoundTeamsReport {
            round_id: "round-2".to_string(),
            teams: Vec::new(),
        });
        state.merge_report(report, 100).expect("report");

        let (selected_report, round) = state.select_round("round-1").expect("round selection");
        assert_eq!(selected_report.current_round_id, "round-1");
        assert_eq!(round.id, "round-1");
    }
}
