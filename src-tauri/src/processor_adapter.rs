use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use r6_processor::{
    analysis::MatchAnalysis,
    models::{
        CanonicalDamageEvent, CanonicalKillEvent, RawRecord, ReplayAction, ReplayBlast,
        ReplayEvent, RoundSummary,
    },
};

use crate::models::{
    DamageBreakdown, FightReport, GadgetReport, HitCounts, HitLocation, MatchReport, PlayerReport,
    PlayerRoundMetadataReport, ReplayActionReport, ReplayBlastReport, ReplayEventReport,
    ReplayKillReport, RoundHealthRecord, RoundReport, RoundTeamsReport, TeamReport, TimelineEvent,
};

pub fn adapt_match_analysis(
    analysis: &MatchAnalysis,
    selected_round_id: &str,
) -> Result<MatchReport, String> {
    let selected_round = analysis
        .rounds
        .iter()
        .find(|round| round.round_id == selected_round_id)
        .ok_or_else(|| format!("Unknown processor round ID: {selected_round_id}"))?;

    let local_player_id = analysis.recorded_by_player.clone();
    let local_player = local_player_id
        .as_deref()
        .and_then(|player_id| player_name(analysis, player_id));
    let round_teams: Vec<RoundTeamsReport> = analysis
        .rounds
        .iter()
        .map(|round| {
            let round_local_team = local_player_id
                .as_deref()
                .and_then(|player_id| player_team(analysis, player_id, &round.round_id));
            RoundTeamsReport {
                round_id: round.round_id.clone(),
                teams: build_teams(analysis, &round.round_id, round_local_team.as_deref()),
            }
        })
        .collect();
    let teams = round_teams
        .iter()
        .find(|round| round.round_id == selected_round_id)
        .map(|round| round.teams.clone())
        .unwrap_or_default();
    let rounds = analysis
        .rounds
        .iter()
        .map(|round| {
            build_round_report(
                analysis,
                round,
                local_player_id.as_deref(),
                local_player.as_deref(),
            )
        })
        .collect();

    Ok(MatchReport {
        match_id: analysis.match_id.clone(),
        map_name: analysis.map.clone(),
        mode: selected_round
            .mode
            .clone()
            .or_else(|| analysis.mode.clone()),
        game_version: analysis.game_version.clone(),
        season: analysis.season.clone(),
        data_source: "replay_export".to_string(),
        current_round_id: selected_round_id.to_string(),
        local_player_id,
        local_player,
        team_names: analysis.team_names.clone(),
        player_round_metadata: player_round_metadata(analysis),
        teams,
        round_teams,
        rounds,
    })
}

fn gadget_team(
    analysis: &MatchAnalysis,
    player_id: &str,
    round_id: &str,
    local_player_id: Option<&str>,
) -> Option<String> {
    let local_team = local_player_id.and_then(|id| player_team(analysis, id, round_id));
    let player_team = player_team(analysis, player_id, round_id);
    match (local_team.as_deref(), player_team.as_deref()) {
        (Some(local), Some(player)) if local == player => Some("ally".to_string()),
        (Some(_), Some(_)) => Some("enemy".to_string()),
        _ => None,
    }
}

fn build_teams(
    analysis: &MatchAnalysis,
    round_id: &str,
    local_team: Option<&str>,
) -> Vec<TeamReport> {
    let player_ids = all_player_ids(analysis);
    let mut groups: BTreeMap<Option<String>, Vec<PlayerReport>> = BTreeMap::new();

    for player_id in player_ids {
        let team_id = player_team(analysis, &player_id, round_id);
        let report = build_player_report(analysis, &player_id, round_id);
        groups.entry(team_id).or_default().push(report);
    }

    let mut teams: Vec<TeamReport> = groups
        .into_iter()
        .map(|(team_id, players)| {
            let is_local_team = team_id
                .as_deref()
                .zip(local_team)
                .map(|(team, local)| team == local);
            let color = is_local_team.map(|is_local| {
                if is_local {
                    "blue".to_string()
                } else {
                    "orange".to_string()
                }
            });
            let label = is_local_team.map(|is_local| {
                if is_local {
                    "YOUR TEAM".to_string()
                } else {
                    "ENEMY TEAM".to_string()
                }
            });
            TeamReport {
                team_name: team_id.as_deref().and_then(|id| team_name(analysis, id)),
                id: team_id,
                label,
                color,
                players,
            }
        })
        .collect();

    teams.sort_by_key(|team| match team.color.as_deref() {
        Some("blue") => 0,
        Some("orange") => 1,
        _ => 2,
    });
    teams
}

fn build_player_report(analysis: &MatchAnalysis, player_id: &str, round_id: &str) -> PlayerReport {
    let round_damage: Vec<&CanonicalDamageEvent> = analysis
        .damage_events
        .iter()
        .filter(|event| event.round_id == round_id)
        .collect();
    let outgoing: Vec<&CanonicalDamageEvent> = round_damage
        .iter()
        .copied()
        .filter(|event| event.attacker_id.as_deref() == Some(player_id))
        .collect();
    let incoming: Vec<&CanonicalDamageEvent> = round_damage
        .iter()
        .copied()
        .filter(|event| event.victim_id == player_id)
        .collect();

    let dealt = sum_damage(&outgoing);
    let taken = sum_damage(&incoming);
    let has_kill_data = analysis
        .kill_events
        .iter()
        .any(|event| event.round_id == round_id);
    let kills = has_kill_data.then(|| {
        analysis
            .kill_events
            .iter()
            .filter(|event| event.round_id == round_id && kill_actor(event) == Some(player_id))
            .count() as u32
    });
    let deaths = has_kill_data.then(|| {
        analysis
            .kill_events
            .iter()
            .filter(|event| event.round_id == round_id && event.victim_id == player_id)
            .count() as u32
    });

    let match_damage_events: Vec<&CanonicalDamageEvent> = analysis
        .damage_events
        .iter()
        .filter(|event| event.attacker_id.as_deref() == Some(player_id))
        .collect();
    let match_damage = sum_damage(&match_damage_events);
    let rounds_played = analysis
        .players
        .get(player_id)
        .map(|player| player.rounds_played.len())
        .filter(|count| *count > 0)
        .or_else(|| {
            analysis
                .player_stats
                .iter()
                .find(|stats| stats.player_id == player_id)
                .map(|stats| stats.rounds_played)
                .filter(|count| *count > 0)
        });
    let avg = match_damage
        .zip(rounds_played)
        .map(|(damage, count)| damage / count as f64);

    let latest_health = analysis
        .health_records
        .iter()
        .filter(|record| record.round_id == round_id && record.player_id == player_id)
        .filter_map(|record| record.timestamp.map(|timestamp| (timestamp, record)))
        .max_by(|(left, _), (right, _)| left.total_cmp(right))
        .map(|(_, record)| record);
    let operator = player_operator(analysis, player_id, round_id);
    let identity = analysis.players.get(player_id);
    PlayerReport {
        id: player_id.to_string(),
        name: player_name(analysis, player_id),
        profile_id: identity.and_then(|player| player.profile_id.clone()),
        account_id: identity.and_then(|player| player.account_id.clone()),
        operator_name: operator.clone(),
        operator,
        dealt,
        taken,
        kills,
        deaths,
        avg,
        health: latest_health.and_then(|record| record.health),
        health_state: latest_health.and_then(|record| record.state.clone()),
        hits: hit_counts(outgoing.iter().chain(incoming.iter()).copied()),
        damage_types: damage_types(outgoing.iter().chain(incoming.iter()).copied()),
        outgoing_damage: outgoing
            .iter()
            .map(|event| damage_breakdown(analysis, event, player_id))
            .collect(),
        incoming_damage: incoming
            .iter()
            .map(|event| {
                let source_id = event.attacker_id.as_deref().unwrap_or("");
                damage_breakdown(analysis, event, source_id)
            })
            .collect(),
    }
}

fn build_round_report(
    analysis: &MatchAnalysis,
    summary: &RoundSummary,
    local_player_id: Option<&str>,
    local_player_name: Option<&str>,
) -> RoundReport {
    let round_id = summary.round_id.as_str();
    let health_records: Vec<RoundHealthRecord> = analysis
        .health_records
        .iter()
        .filter(|record| record.round_id == round_id)
        .map(|record| RoundHealthRecord {
            player_id: record.player_id.clone(),
            timestamp: record.timestamp,
            health: record.health,
            max_health: record.max_health,
            state: record.state.clone(),
            cause: record.cause.clone(),
            by: record.by.clone(),
            source_file: record.source_file.clone(),
            source_row: record.source_row,
        })
        .collect();

    let replay_events: Vec<ReplayEventReport> = analysis
        .events
        .iter()
        .filter(|event| event.round_id.as_deref() == Some(round_id))
        .map(replay_event_report)
        .collect();
    let actions: Vec<ReplayActionReport> = analysis
        .actions
        .iter()
        .filter(|action| action.round_id.as_deref() == Some(round_id))
        .map(replay_action_report)
        .collect();
    let kills: Vec<ReplayKillReport> = analysis
        .kill_events
        .iter()
        .filter(|event| event.round_id == round_id)
        .map(|event| replay_kill_report(analysis, event))
        .collect();
    let blasts: Vec<ReplayBlastReport> = analysis
        .blasts
        .iter()
        .filter(|blast| blast.round_id.as_deref() == Some(round_id))
        .map(replay_blast_report)
        .collect();

    let fights = local_player_id
        .map(|local_id| build_fights(analysis, round_id, local_id))
        .unwrap_or_default();
    let gadgets = build_gadgets(analysis, round_id, local_player_id);
    let timeline = build_timeline(
        analysis,
        summary,
        local_player_id,
        local_player_name,
        &gadgets,
    );

    RoundReport {
        id: round_id.to_string(),
        number: summary.round_number,
        mode: summary.mode.clone(),
        preparation_phase_duration: summary.preparation_phase_duration,
        action_phase_duration: summary.action_phase_duration,
        end_phase_duration: summary.end_phase_duration,
        plant_timestamp: summary.plant_timestamp,
        plant_clock: summary.plant_clock.clone(),
        health_records,
        replay_events,
        kills,
        actions,
        blasts,
        fights,
        timeline,
        gadgets,
    }
}

fn build_fights(
    analysis: &MatchAnalysis,
    round_id: &str,
    local_player_id: &str,
) -> Vec<FightReport> {
    let mut opponent_ids = BTreeSet::new();
    for event in analysis
        .damage_events
        .iter()
        .filter(|event| event.round_id == round_id)
    {
        if event.attacker_id.as_deref() == Some(local_player_id) {
            opponent_ids.insert(event.victim_id.clone());
        } else if event.victim_id == local_player_id {
            if let Some(attacker_id) = &event.attacker_id {
                opponent_ids.insert(attacker_id.clone());
            }
        }
    }
    for event in analysis
        .kill_events
        .iter()
        .filter(|event| event.round_id == round_id)
    {
        if kill_actor(event) == Some(local_player_id) {
            opponent_ids.insert(event.victim_id.clone());
        } else if event.victim_id == local_player_id {
            if let Some(killer_id) = kill_actor(event) {
                opponent_ids.insert(killer_id.to_string());
            }
        }
    }
    opponent_ids.remove(local_player_id);

    opponent_ids
        .into_iter()
        .filter_map(|opponent_id| {
            let outgoing: Vec<&CanonicalDamageEvent> = analysis
                .damage_events
                .iter()
                .filter(|event| {
                    event.round_id == round_id
                        && event.attacker_id.as_deref() == Some(local_player_id)
                        && event.victim_id == opponent_id
                })
                .collect();
            let incoming: Vec<&CanonicalDamageEvent> = analysis
                .damage_events
                .iter()
                .filter(|event| {
                    event.round_id == round_id
                        && event.attacker_id.as_deref() == Some(opponent_id.as_str())
                        && event.victim_id == local_player_id
                })
                .collect();
            let relevant_kills: Vec<&CanonicalKillEvent> = analysis
                .kill_events
                .iter()
                .filter(|event| {
                    event.round_id == round_id
                        && ((kill_actor(event) == Some(local_player_id)
                            && event.victim_id == opponent_id)
                            || (kill_actor(event) == Some(opponent_id.as_str())
                                && event.victim_id == local_player_id))
                })
                .collect();
            if outgoing.is_empty() && incoming.is_empty() && relevant_kills.is_empty() {
                return None;
            }

            let fight_events: Vec<&CanonicalDamageEvent> =
                outgoing.iter().chain(incoming.iter()).copied().collect();
            let all_timestamps_known = !fight_events.is_empty()
                && fight_events.iter().all(|event| event.timestamp.is_some());
            let min_timestamp = all_timestamps_known.then(|| {
                fight_events
                    .iter()
                    .filter_map(|event| event.timestamp)
                    .fold(f64::INFINITY, f64::min)
            });
            let max_timestamp = all_timestamps_known.then(|| {
                fight_events
                    .iter()
                    .filter_map(|event| event.timestamp)
                    .fold(f64::NEG_INFINITY, f64::max)
            });
            let first_event = all_timestamps_known
                .then(|| {
                    fight_events
                        .iter()
                        .min_by(|left, right| {
                            left.timestamp
                                .unwrap_or_default()
                                .total_cmp(&right.timestamp.unwrap_or_default())
                        })
                        .copied()
                })
                .flatten();
            let first_hit_timestamp = min_timestamp.filter(|value| value.is_finite());
            let hit_back_event = incoming
                .iter()
                .filter(|event| event.timestamp.is_some())
                .min_by(|left, right| {
                    left.timestamp
                        .unwrap_or_default()
                        .total_cmp(&right.timestamp.unwrap_or_default())
                })
                .copied();
            let length_seconds = min_timestamp
                .zip(max_timestamp)
                .map(|(start, end)| end - start)
                .filter(|length| length.is_finite() && *length >= 0.0);
            let (won, outcome) = fight_outcome(&relevant_kills, local_player_id, &opponent_id);
            let health_in_range = |player_id: &str| {
                let mut samples: Vec<&r6_processor::models::HealthRecord> = analysis
                    .health_records
                    .iter()
                    .filter(|record| {
                        record.round_id == round_id
                            && record.player_id == player_id
                            && match (min_timestamp, max_timestamp, record.timestamp) {
                                (Some(start), Some(end), Some(timestamp)) => {
                                    timestamp >= start && timestamp <= end
                                }
                                _ => false,
                            }
                    })
                    .collect();
                samples.sort_by(|left, right| {
                    left.timestamp
                        .unwrap_or_default()
                        .total_cmp(&right.timestamp.unwrap_or_default())
                });
                samples
            };
            let your_samples = health_in_range(local_player_id);
            let enemy_samples = health_in_range(&opponent_id);
            let your_hp = your_samples
                .iter()
                .filter_map(|record| record.health)
                .collect();
            let enemy_hp = enemy_samples
                .iter()
                .filter_map(|record| record.health)
                .collect();
            let survival_health = your_samples.last().and_then(|record| {
                (record.state.as_deref() == Some("alive"))
                    .then_some(record.health)
                    .flatten()
            });

            // The fight row shows the weapon that killed the player who died
            // in this fight, so the kill event (either direction) is the first
            // source. When nobody died, use the lethal hit, then any recorded
            // weapon. Each entry keeps the weapon owner so the weapon ID comes
            // from that player's loadout.
            let mut kill_weapons = BTreeMap::<String, (String, String)>::new();
            for event in relevant_kills.iter() {
                let Some(killer_id) = kill_actor(event) else {
                    continue;
                };
                let Some(raw_weapon) = replay_kill_weapon(analysis, event) else {
                    continue;
                };
                let key = weapon_key(&raw_weapon);
                if !key.is_empty() {
                    kill_weapons
                        .entry(key)
                        .or_insert_with(|| (raw_weapon, killer_id.to_string()));
                }
            }
            let lethal_damage_weapons: BTreeMap<String, (String, String)> = outgoing
                .iter()
                .chain(incoming.iter())
                .filter(|event| event.lethal == Some(true))
                .filter_map(|event| {
                    let killer_id = event.attacker_id.as_deref()?;
                    let raw_weapon = resolved_damage_source(analysis, event, killer_id).0?;
                    let key = weapon_key(&raw_weapon);
                    (!key.is_empty()).then(|| (key, (raw_weapon, killer_id.to_string())))
                })
                .collect();
            let outgoing_damage_weapons: BTreeMap<String, (String, String)> = outgoing
                .iter()
                .filter(|event| event.deduplication_status == "unique")
                .filter_map(|event| {
                    let raw_weapon = resolved_damage_weapon(analysis, event, local_player_id)?;
                    let key = weapon_key(&raw_weapon);
                    (!key.is_empty())
                        .then(|| (key, (raw_weapon, local_player_id.to_string())))
                })
                .collect();
            let pick_single = |entries: BTreeMap<String, (String, String)>,
                               prefer_local: bool|
             -> Option<(String, String)> {
                if entries.len() == 1 {
                    entries.into_values().next()
                } else if prefer_local {
                    entries
                        .into_values()
                        .find(|(_, killer_id)| killer_id == local_player_id)
                } else {
                    None
                }
            };
            let selected_weapon = pick_single(kill_weapons, true)
                .or_else(|| pick_single(lethal_damage_weapons, true))
                .or_else(|| pick_single(outgoing_damage_weapons, false));
            let weapon = selected_weapon.as_ref().map(|(name, _)| name.clone());
            let weapon_id = selected_weapon.as_ref().and_then(|(name, killer_id)| {
                weapon_id_for_player(analysis, killer_id, round_id, name)
            });
            // A death in the fight is a kill event, not a damage total reaching
            // zero. Damage can reach zero while the player is only downed.
            let outgoing_kill = relevant_kills.iter().copied().find(|event| {
                kill_actor(event) == Some(local_player_id) && event.victim_id == opponent_id
            });
            let incoming_kill = relevant_kills.iter().copied().find(|event| {
                kill_actor(event) == Some(opponent_id.as_str())
                    && event.victim_id == local_player_id
            });
            let kill_location = |event: &CanonicalKillEvent| {
                event.hit_region.as_deref().and_then(hit_location)
            };
            let outgoing_lethal = outgoing_kill.and_then(|event| {
                kill_location(event).or_else(|| lethal_location(outgoing.iter().copied()))
            });
            let incoming_lethal = incoming_kill.and_then(|event| {
                kill_location(event).or_else(|| lethal_location(incoming.iter().copied()))
            });
            let first_hit = first_event.and_then(|event| event.round_clock.clone());
            let hit_back = hit_back_event.and_then(|event| event.round_clock.clone());

            Some(FightReport {
                id: format!("{round_id}:{opponent_id}"),
                opponent_id: Some(opponent_id.clone()),
                opponent: player_name(analysis, &opponent_id),
                operator_name: player_operator(analysis, &opponent_id, round_id),
                operator: player_operator(analysis, &opponent_id, round_id),
                weapon,
                weapon_id,
                outgoing: sum_damage(&outgoing),
                incoming: sum_damage(&incoming),
                outgoing_hits: hit_counts(outgoing.iter().copied()),
                incoming_hits: hit_counts(incoming.iter().copied()),
                outgoing_lethal,
                incoming_lethal,
                first_hit,
                hit_back,
                length: length_seconds.map(|length| format!("{length:.2}s")),
                first_hit_timestamp,
                hit_back_timestamp: hit_back_event.and_then(|event| event.timestamp),
                length_seconds,
                survival_health,
                your_hp,
                enemy_hp,
                outgoing_damage: outgoing
                    .iter()
                    .map(|event| damage_breakdown(analysis, event, local_player_id))
                    .collect(),
                incoming_damage: incoming
                    .iter()
                    .map(|event| {
                        damage_breakdown(
                            analysis,
                            event,
                            event.attacker_id.as_deref().unwrap_or(""),
                        )
                    })
                    .collect(),
                damage_types: damage_types(outgoing.iter().chain(incoming.iter()).copied()),
                won,
                outcome,
            })
        })
        .collect()
}

fn fight_outcome(
    kills: &[&CanonicalKillEvent],
    local_player_id: &str,
    opponent_id: &str,
) -> (Option<bool>, Option<String>) {
    let local_kill = kills
        .iter()
        .any(|event| kill_actor(event) == Some(local_player_id));
    let opponent_kill = kills
        .iter()
        .any(|event| kill_actor(event) == Some(opponent_id));

    match (local_kill, opponent_kill) {
        (true, false) => (Some(true), Some("won".to_string())),
        (false, true) => (Some(false), Some("lost".to_string())),
        (true, true) | (false, false) => (None, None),
    }
}

fn kill_actor(event: &CanonicalKillEvent) -> Option<&str> {
    event.killer_id.as_deref().or(event.credited_to.as_deref())
}

fn replay_kill_weapon(analysis: &MatchAnalysis, event: &CanonicalKillEvent) -> Option<String> {
    let weapon = event
        .weapon
        .clone()
        .or_else(|| {
            let killer_id = event.killer_id.as_deref()?;
            let timestamp = event.timestamp?;
            let candidates: BTreeMap<String, String> = analysis
                .events
                .iter()
                .filter(|candidate| {
                    candidate.round_id.as_deref() == Some(event.round_id.as_str())
                        && candidate
                            .event_type
                            .as_deref()
                            .is_some_and(|kind| kind.eq_ignore_ascii_case("kill"))
                        && candidate.player_id.as_deref() == Some(killer_id)
                        && candidate.target_id.as_deref() == Some(event.victim_id.as_str())
                        && candidate.timestamp == Some(timestamp)
                })
                .filter_map(|candidate| candidate.weapon.as_deref())
                .filter_map(|name| {
                    let key = weapon_key(name);
                    (!key.is_empty()).then(|| (key, name.to_string()))
                })
                .collect();
            (candidates.len() == 1)
                .then(|| candidates.into_values().next())
                .flatten()
        })
        .or_else(|| {
            let killer_id = kill_actor(event)?;
            let timestamp = event.timestamp?;
            let candidates: BTreeSet<_> = analysis
                .damage_events
                .iter()
                .filter(|damage| {
                    damage.round_id == event.round_id
                        && damage.attacker_id.as_deref() == Some(killer_id)
                        && damage.victim_id == event.victim_id
                        && damage
                            .timestamp
                            .is_some_and(|value| (value - timestamp).abs() <= 0.25)
                })
                .filter_map(|damage| resolved_damage_source(analysis, damage, killer_id).0)
                .collect();
            (candidates.len() == 1)
                .then(|| candidates.into_iter().next())
                .flatten()
        })?;

    Some(match kill_actor(event) {
        Some(killer_id) => {
            weapon_display_name_for_player(analysis, killer_id, &event.round_id, &weapon)
        }
        None => weapon,
    })
}

fn build_timeline(
    analysis: &MatchAnalysis,
    summary: &RoundSummary,
    local_player_id: Option<&str>,
    local_player_name: Option<&str>,
    gadgets: &[GadgetReport],
) -> Vec<TimelineEvent> {
    let round_id = summary.round_id.as_str();
    let duration = round_duration(summary);
    let mut timeline = Vec::new();

    for event in analysis.damage_events.iter().filter(|event| {
        event.round_id == round_id
            && event.deduplication_status == "unique"
            && local_player_id
                .map(|local| {
                    event.attacker_id.as_deref() == Some(local) || event.victim_id == local
                })
                .unwrap_or(false)
    }) {
        let Some(x) = timeline_x(event.timestamp, duration) else {
            continue;
        };
        let actor_id = event.attacker_id.clone();
        let target_id = Some(event.victim_id.clone());
        let actor = actor_id
            .as_deref()
            .and_then(|id| player_name(analysis, id))
            .or_else(|| event.attacker_name.clone())
            .or_else(|| {
                (actor_id.as_deref() == local_player_id)
                    .then(|| local_player_name.map(str::to_string))
                    .flatten()
            });
        let target = event
            .victim_name
            .clone()
            .or_else(|| player_name(analysis, &event.victim_id));
        let weapon = actor_id
            .as_deref()
            .and_then(|id| resolved_damage_weapon(analysis, event, id));
        let weapon_id = actor_id.as_deref().and_then(|id| {
            weapon
                .as_deref()
                .and_then(|name| weapon_id_for_player(analysis, id, round_id, name))
        });
        timeline.push(TimelineEvent {
            key: event.event_id.clone(),
            row: "you".to_string(),
            x: Some(x),
            kind: "hit".to_string(),
            team: actor_id
                .as_deref()
                .and_then(|id| team_color(analysis, id, round_id, local_player_id)),
            label: weapon.clone().unwrap_or_else(|| "Damage".to_string()),
            actor,
            target,
            clock: event.round_clock.clone(),
            damage: event.damage,
            room: None,
            timestamp: event.timestamp,
            actor_id,
            target_id,
            weapon,
            weapon_id,
            hit_region: event.hit_region.clone(),
            hit_side: event.hit_side.clone(),
            source_file: Some(event.source_file.clone()),
            source_row: Some(event.source_row),
            detail: event.cause.clone(),
            confidence: Some(event.attribution_confidence.as_str().to_string()),
        });
    }

    for event in analysis
        .kill_events
        .iter()
        .filter(|event| event.round_id == round_id)
    {
        let Some(x) = timeline_x(event.timestamp, duration) else {
            continue;
        };
        let actor_id = kill_actor(event).map(str::to_string);
        let weapon = replay_kill_weapon(analysis, event);
        let weapon_id = kill_actor(event).and_then(|id| {
            weapon
                .as_deref()
                .and_then(|name| weapon_id_for_player(analysis, id, round_id, name))
        });
        timeline.push(TimelineEvent {
            key: format!("kill:{}:{}", event.source_file, event.source_row),
            row: "kills".to_string(),
            x: Some(x),
            kind: "kill".to_string(),
            team: kill_actor(event)
                .and_then(|id| team_color(analysis, id, round_id, local_player_id)),
            label: event
                .kill_type
                .clone()
                .unwrap_or_else(|| "Kill".to_string()),
            actor: event
                .killer_name
                .clone()
                .or_else(|| kill_actor(event).and_then(|id| player_name(analysis, id))),
            target: event
                .victim_name
                .clone()
                .or_else(|| player_name(analysis, &event.victim_id)),
            clock: event.round_clock.clone(),
            damage: event.damage,
            room: event
                .victim_room
                .clone()
                .or_else(|| event.killer_room.clone()),
            timestamp: event.timestamp,
            actor_id,
            target_id: Some(event.victim_id.clone()),
            weapon,
            weapon_id,
            hit_region: event.hit_region.clone(),
            hit_side: event.hit_side.clone(),
            source_file: Some(event.source_file.clone()),
            source_row: Some(event.source_row),
            detail: event.kill_type.clone(),
            confidence: event.exporter_confidence.clone(),
        });
    }

    if let (Some(timestamp), Some(x)) = (
        summary.plant_timestamp,
        timeline_x(summary.plant_timestamp, duration),
    ) {
        timeline.push(TimelineEvent {
            key: format!("plant:{round_id}"),
            row: "plant".to_string(),
            x: Some(x),
            kind: "plant".to_string(),
            team: None,
            label: "Plant".to_string(),
            actor: None,
            target: None,
            clock: summary.plant_clock.clone(),
            damage: None,
            room: None,
            timestamp: Some(timestamp),
            actor_id: None,
            target_id: None,
            weapon: None,
            weapon_id: None,
            hit_region: None,
            hit_side: None,
            source_file: None,
            source_row: None,
            detail: None,
            confidence: None,
        });
    }

    for gadget in gadgets {
        let Some(x) = timeline_x(gadget.timestamp, duration) else {
            continue;
        };
        let actor_id = gadget.actor_id.clone();
        let actor = actor_id.as_deref().and_then(|id| player_name(analysis, id));
        timeline.push(TimelineEvent {
            key: gadget.marker.clone(),
            row: "gadgets".to_string(),
            x: Some(x),
            kind: "gadget".to_string(),
            team: gadget.team.as_deref().map(|team| {
                if team == "ally" {
                    "blue".to_string()
                } else {
                    "orange".to_string()
                }
            }),
            label: gadget
                .name
                .clone()
                .or_else(|| gadget.activity.clone())
                .unwrap_or_else(|| "Gadget activity".to_string()),
            actor,
            target: gadget
                .target_id
                .as_deref()
                .and_then(|id| player_name(analysis, id)),
            clock: gadget.clock.clone(),
            damage: gadget.damage,
            room: gadget.room.clone(),
            timestamp: gadget.timestamp,
            actor_id,
            target_id: gadget.target_id.clone(),
            weapon: None,
            weapon_id: None,
            hit_region: None,
            hit_side: None,
            source_file: gadget.source_file.clone(),
            source_row: gadget.source_row,
            detail: gadget.detail.clone().or_else(|| gadget.activity.clone()),
            confidence: None,
        });
    }
    timeline.sort_by(|left, right| {
        left.timestamp
            .unwrap_or_default()
            .total_cmp(&right.timestamp.unwrap_or_default())
    });
    timeline
}

fn build_gadgets(
    analysis: &MatchAnalysis,
    round_id: &str,
    local_player_id: Option<&str>,
) -> Vec<GadgetReport> {
    let mut gadgets = Vec::new();
    let mut seen_actions = BTreeSet::new();

    for action in analysis.actions.iter().filter(|action| {
        action.round_id.as_deref() == Some(round_id)
            && is_primary_gadget_action(action)
            && !is_duplicate_unphased_ability(analysis, action)
            && !is_duplicate_numeric_phase_ability(analysis, action)
    }) {
        let Some(name) = clean_gadget_name(action.item.as_deref()) else {
            continue;
        };
        let action_key = format!(
            "{}|{}|{}|{}|{}|{}",
            action.player_id.as_deref().unwrap_or_default(),
            name.to_ascii_lowercase(),
            action
                .action
                .as_deref()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            action
                .phase
                .as_deref()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            action
                .timestamp
                .map(|timestamp| format!("{timestamp:.3}"))
                .unwrap_or_default(),
            action.item_id.as_deref().unwrap_or_default()
        );
        if !seen_actions.insert(action_key) {
            continue;
        }
        let id = format!("action:{round_id}:{}", action.source_row);
        let actor_id = known_player_id(analysis, action.player_id.as_deref());
        let detail = None::<String>;
        gadgets.push(GadgetReport {
            marker: id.clone(),
            id,
            team: actor_id
                .as_deref()
                .and_then(|player_id| gadget_team(analysis, player_id, round_id, local_player_id)),
            name: Some(name),
            room: None,
            floor: None,
            owner: actor_id
                .as_deref()
                .and_then(|player_id| player_name(analysis, player_id)),
            damage: None,
            clock: action
                .timestamp
                .and_then(|timestamp| round_clock_at(analysis, round_id, timestamp)),
            glyph: None,
            lethal: None,
            activity: action.action.clone(),
            event_type: Some("action".to_string()),
            actor_id,
            target_id: None,
            timestamp: action.timestamp,
            detail,
            source_file: Some(action.source_file.clone()),
            source_row: Some(action.source_row),
        });
    }

    let mut seen_blasts = BTreeSet::new();
    for blast in analysis
        .blasts
        .iter()
        .filter(|blast| blast.round_id.as_deref() == Some(round_id))
    {
        let Some(name) = clean_gadget_name(blast.gadget.as_deref()) else {
            continue;
        };
        if let Some(effect) = blast.effect.as_deref() {
            if !seen_blasts.insert(effect.to_string()) {
                continue;
            }
        }
        let id = format!("blast:{round_id}:{}", blast.source_row);
        let actor_id = blast
            .player_by
            .as_deref()
            .filter(|value| value.eq_ignore_ascii_case("operator"))
            .and_then(|_| known_player_id(analysis, blast.player_id.as_deref()));
        let detail: Option<String> = None;
        let _ = blast.destroys;
        if matching_action_index(&gadgets, actor_id.as_deref(), &name, blast.timestamp, 30.0).is_some() {
            continue;
        }
        gadgets.push(GadgetReport {
            marker: id.clone(),
            id,
            team: actor_id
                .as_deref()
                .and_then(|player_id| gadget_team(analysis, player_id, round_id, local_player_id)),
            name: Some(name),
            room: None,
            floor: None,
            owner: actor_id
                .as_deref()
                .and_then(|player_id| player_name(analysis, player_id)),
            damage: None,
            clock: blast
                .timestamp
                .and_then(|timestamp| round_clock_at(analysis, round_id, timestamp)),
            glyph: None,
            lethal: None,
            activity: Some("blast".to_string()),
            event_type: Some("blast".to_string()),
            actor_id,
            target_id: None,
            timestamp: blast.timestamp,
            detail,
            source_file: Some(blast.source_file.clone()),
            source_row: Some(blast.source_row),
        });
    }

    let mut effect_groups: Vec<GadgetReport> = Vec::new();
    let mut effect_indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_effect_targets = BTreeSet::new();
    for record in round_dataset_records(analysis, round_id, "player_effects.csv") {
        let effect = record.get("effect");
        let source = record.get("source");
        let Some(name) = clean_gadget_name(source).or_else(|| clean_gadget_name(effect)) else {
            continue;
        };
        let actor_id = known_player_id(analysis, record.get("by"));
        let target_id = record.get("player").map(str::to_string);
        let timestamp = record.get_f64("t");
        let group_key = gadget_event_group_key(
            &name,
            actor_id.as_deref(),
            record.get("object"),
            timestamp,
            record.row_number,
        );
        let target_key = format!("{group_key}|{}", target_id.as_deref().unwrap_or(""));
        if !seen_effect_targets.insert(target_key) {
            continue;
        }
        let detail = None::<String>;
        let _ = target_id;
        if let Some(index) = effect_indices.get(&group_key).copied() {
            if effect_groups[index].target_id != target_id {
                effect_groups[index].target_id = None;
            }
            let _ = detail;
        } else {
            let id = format!("player-effect:{round_id}:{}", record.row_number);
            let mut gadget = GadgetReport {
                marker: id.clone(),
                id,
                team: actor_id.as_deref().and_then(|player_id| {
                    gadget_team(analysis, player_id, round_id, local_player_id)
                }),
                name: Some(name),
                room: record.get("room").map(str::to_string),
                floor: None,
                owner: actor_id
                    .as_deref()
                    .and_then(|player_id| player_name(analysis, player_id)),
                damage: None,
                clock: record.get("clock").map(str::to_string).or_else(|| {
                    timestamp.and_then(|time| round_clock_at(analysis, round_id, time))
                }),
                glyph: None,
                lethal: None,
                activity: effect.map(str::to_string),
                event_type: Some("player_effect".to_string()),
                actor_id,
                target_id,
                timestamp,
                detail: None,
                source_file: Some(record.source_file.clone()),
                source_row: Some(record.row_number),
            };
            let _ = (&mut gadget, detail);
            effect_indices.insert(group_key, effect_groups.len());
            effect_groups.push(gadget);
        }
    }
    merge_or_append_activities(&mut gadgets, effect_groups, "player_effect", false);

    let mut heal_groups: Vec<GadgetReport> = Vec::new();
    let mut heal_indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_heal_targets = BTreeSet::new();
    for record in round_dataset_records(analysis, round_id, "heals.csv") {
        let (Some(source), Some(target_id)) = (record.get("source"), record.get("player")) else {
            continue;
        };
        let Some(name) = clean_gadget_name(Some(source)) else {
            continue;
        };
        let actor_id = known_player_id(analysis, record.get("by"));
        let timestamp = record.get_f64("t");
        let group_key = gadget_event_group_key(
            &name,
            actor_id.as_deref(),
            None,
            timestamp,
            record.row_number,
        );
        if !seen_heal_targets.insert(format!("{group_key}|{target_id}")) {
            continue;
        }
        let detail = None::<String>;
        if let Some(index) = heal_indices.get(&group_key).copied() {
            if heal_groups[index].target_id.as_deref() != Some(target_id) {
                heal_groups[index].target_id = None;
            }
            let _ = detail;
        } else {
            let id = format!("heal:{round_id}:{}", record.row_number);
            let mut gadget = GadgetReport {
                marker: id.clone(),
                id,
                team: actor_id.as_deref().and_then(|player_id| {
                    gadget_team(analysis, player_id, round_id, local_player_id)
                }),
                name: Some(name),
                room: None,
                floor: None,
                owner: actor_id
                    .as_deref()
                    .and_then(|player_id| player_name(analysis, player_id)),
                damage: None,
                clock: record.get("clock").map(str::to_string).or_else(|| {
                    timestamp.and_then(|time| round_clock_at(analysis, round_id, time))
                }),
                glyph: None,
                lethal: None,
                activity: Some("heal".to_string()),
                event_type: Some("heal".to_string()),
                actor_id,
                target_id: Some(target_id.to_string()),
                timestamp,
                detail: None,
                source_file: Some(record.source_file.clone()),
                source_row: Some(record.row_number),
            };
            let _ = (&mut gadget, detail);
            heal_indices.insert(group_key, heal_groups.len());
            heal_groups.push(gadget);
        }
    }
    merge_or_append_activities(&mut gadgets, heal_groups, "heal", true);

    let mut seen_reinforcements = BTreeSet::new();
    for record in round_dataset_records(analysis, round_id, "reinforcements.csv") {
        let player_id = known_player_id(analysis, record.get("player"));
        let timestamp = record.get_f64("t");
        let unique_id = record.get("object").map(str::to_string).unwrap_or_else(|| {
            format!(
                "{}|{}|{}",
                player_id.as_deref().unwrap_or(""),
                timestamp
                    .map(|time| format!("{time:.3}"))
                    .unwrap_or_default(),
                record.get("on").unwrap_or("")
            )
        });
        if !seen_reinforcements.insert(unique_id) {
            continue;
        };
        let id = format!("reinforcement:{round_id}:{}", record.row_number);
        gadgets.push(GadgetReport {
            marker: id.clone(),
            id,
            team: player_id
                .as_deref()
                .and_then(|player_id| gadget_team(analysis, player_id, round_id, local_player_id)),
            name: Some("Reinforcement".to_string()),
            room: record.get("room").map(str::to_string),
            floor: None,
            owner: player_id
                .as_deref()
                .and_then(|player_id| player_name(analysis, player_id)),
            damage: None,
            clock: record
                .get("clock")
                .map(str::to_string)
                .or_else(|| timestamp.and_then(|time| round_clock_at(analysis, round_id, time))),
            glyph: None,
            lethal: None,
            activity: record.get("result").map(str::to_string),
            event_type: Some("reinforcement".to_string()),
            actor_id: player_id,
            target_id: None,
            timestamp,
            detail: None,
            source_file: Some(record.source_file.clone()),
            source_row: Some(record.row_number),
        });
    }

    gadgets.sort_by(|left, right| {
        left.timestamp
            .unwrap_or(f64::INFINITY)
            .total_cmp(&right.timestamp.unwrap_or(f64::INFINITY))
    });
    gadgets
}

fn clean_gadget_name(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty()
        || ["unknown", "none", "null", "untitled", "n/a"]
            .iter()
            .any(|invalid| value.eq_ignore_ascii_case(invalid))
    {
        None
    } else {
        Some(value.to_string())
    }
}

fn known_player_id(analysis: &MatchAnalysis, player_id: Option<&str>) -> Option<String> {
    player_id
        .filter(|id| analysis.players.contains_key(*id))
        .map(str::to_string)
}

fn is_primary_gadget_action(action: &ReplayAction) -> bool {
    let (Some(name), Some(action_name)) = (
        clean_gadget_name(action.item.as_deref()),
        action.action.as_deref(),
    ) else {
        return false;
    };
    if name.eq_ignore_ascii_case("Reinforcement")
        || action_name.trim().is_empty()
        || action_name.eq_ignore_ascii_case("none")
    {
        return false;
    }
    let phase = action.phase.as_deref().unwrap_or_default().trim();
    match phase.to_ascii_lowercase().as_str() {
        "take_out" | "hold" | "put_away" => false,
        "placing" | "release" => true,
        "action" => matches!(
            action_name.to_ascii_lowercase().as_str(),
            "ability" | "throw" | "drone"
        ),
        "" => matches!(
            action_name.to_ascii_lowercase().as_str(),
            "ability" | "throw" | "drone"
        ),
        _ if phase.parse::<u32>().is_ok() => !action_name.eq_ignore_ascii_case("deploy"),
        _ => false,
    }
}

fn is_duplicate_unphased_ability(analysis: &MatchAnalysis, action: &ReplayAction) -> bool {
    if !action
        .action
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("ability"))
        || action
            .phase
            .as_deref()
            .is_some_and(|phase| !phase.trim().is_empty())
    {
        return false;
    }
    let (Some(timestamp), Some(player_id), Some(item_id)) = (
        action.timestamp,
        action.player_id.as_deref(),
        action.item_id.as_deref(),
    ) else {
        return false;
    };
    // Suppress if a phased (numeric) ability for the same player+item is nearby — that
    // row is the canonical entry and this unphased echo is redundant.
    let has_phased_companion = analysis.actions.iter().any(|candidate| {
        candidate.round_id == action.round_id
            && candidate.player_id.as_deref() == Some(player_id)
            && candidate.item_id.as_deref() == Some(item_id)
            && candidate
                .action
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case("ability"))
            && candidate
                .phase
                .as_deref()
                .is_some_and(|phase| phase.trim().parse::<u32>().is_ok())
            && candidate
                .timestamp
                .is_some_and(|candidate_time| (candidate_time - timestamp).abs() <= 0.75)
    });
    if has_phased_companion {
        return true;
    }
    // Also suppress if an earlier unphased ability for the same player+item already
    // appeared within a 5-second activation window. Some gadgets (e.g. E-HEAL Monitor)
    // emit two unphased rows per use with no phased companion. Only the first is kept.
    analysis.actions.iter().any(|candidate| {
        candidate.round_id == action.round_id
            && candidate.player_id.as_deref() == Some(player_id)
            && candidate.item_id.as_deref() == Some(item_id)
            && candidate
                .action
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case("ability"))
            && candidate
                .phase
                .as_deref()
                .map(|phase| phase.trim().is_empty())
                .unwrap_or(true)
            && candidate.timestamp.is_some_and(|earlier| {
                // Earlier row (strictly before this one) within 5 seconds
                earlier < timestamp && timestamp - earlier <= 5.0
            })
    })
}

/// Returns true when a numeric-phase ability row is a continuation echo of an earlier
/// numeric-phase row for the same player and item within the same activation window.
///
/// Some gadgets (e.g. Soliton Radar) emit multiple `phase=N` rows during a single
/// activation: an initial row and one or more confirmation rows a second or two later.
/// Only the first row in each window represents a distinct use; subsequent rows within
/// 5 seconds of an earlier numeric-phase row for the same player and item are suppressed.
fn is_duplicate_numeric_phase_ability(analysis: &MatchAnalysis, action: &ReplayAction) -> bool {
    let phase = action.phase.as_deref().unwrap_or_default().trim();
    if phase.parse::<u32>().is_err() {
        return false;
    }
    if !action
        .action
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("ability"))
    {
        return false;
    }
    let (Some(timestamp), Some(player_id), Some(item_id)) = (
        action.timestamp,
        action.player_id.as_deref(),
        action.item_id.as_deref(),
    ) else {
        return false;
    };
    // Look for an earlier numeric-phase ability row for the same player and item
    // that falls within a 5-second activation window preceding this row.
    analysis.actions.iter().any(|candidate| {
        candidate.round_id == action.round_id
            && candidate.player_id.as_deref() == Some(player_id)
            && candidate.item_id.as_deref() == Some(item_id)
            && candidate
                .action
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case("ability"))
            && candidate
                .phase
                .as_deref()
                .is_some_and(|phase| phase.trim().parse::<u32>().is_ok())
            && candidate.timestamp.is_some_and(|earlier| {
                // Earlier row (strictly before this one) within 5 seconds
                earlier < timestamp && timestamp - earlier <= 5.0
            })
    })
}

fn normalized_gadget_name(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn gadget_event_group_key(
    name: &str,
    actor_id: Option<&str>,
    object: Option<&str>,
    timestamp: Option<f64>,
    row_number: usize,
) -> String {
    format!(
        "{}|{}|{}|{}",
        normalized_gadget_name(name),
        actor_id.unwrap_or_default(),
        object.unwrap_or_default(),
        timestamp
            .map(|value| format!("{value:.3}"))
            .unwrap_or_else(|| format!("row:{row_number}"))
    )
}

fn append_gadget_detail(gadget: &mut GadgetReport, detail: String) {
    let detail = detail.trim();
    if detail.is_empty()
        || gadget
            .detail
            .as_deref()
            .is_some_and(|existing| existing.split(" · ").any(|part| part == detail))
    {
        return;
    }
    gadget.detail = Some(match gadget.detail.take() {
        Some(existing) if !existing.is_empty() => format!("{existing} · {detail}"),
        _ => detail.to_string(),
    });
}

fn matching_action_index(
    gadgets: &[GadgetReport],
    actor_id: Option<&str>,
    name: &str,
    timestamp: Option<f64>,
    max_age: f64,
) -> Option<usize> {
    let (Some(actor_id), Some(timestamp)) = (actor_id, timestamp) else {
        return None;
    };
    gadgets
        .iter()
        .enumerate()
        .filter(|(_, gadget)| {
            gadget.event_type.as_deref() == Some("action")
                && gadget.actor_id.as_deref() == Some(actor_id)
                && gadget.name.as_deref().is_some_and(|candidate| {
                    normalized_gadget_name(candidate) == normalized_gadget_name(name)
                })
                && gadget.timestamp.is_some_and(|action_time| {
                    action_time <= timestamp && timestamp - action_time <= max_age
                })
        })
        .max_by(|(_, left), (_, right)| {
            left.timestamp
                .unwrap_or_default()
                .total_cmp(&right.timestamp.unwrap_or_default())
        })
        .map(|(index, _)| index)
}

fn merge_or_append_activities(
    gadgets: &mut Vec<GadgetReport>,
    activities: Vec<GadgetReport>,
    event_type: &str,
    allow_finka_heal_match: bool,
) {
    for activity in activities {
        let matching = matching_action_index(
            gadgets,
            activity.actor_id.as_deref(),
            activity.name.as_deref().unwrap_or_default(),
            activity.timestamp,
            3.0,
        )
        .or_else(|| {
            if !allow_finka_heal_match
                || !activity
                    .name
                    .as_deref()
                    .is_some_and(|name| normalized_gadget_name(name) == "finka")
            {
                return None;
            }
            let (Some(actor_id), Some(timestamp)) =
                (activity.actor_id.as_deref(), activity.timestamp)
            else {
                return None;
            };
            gadgets
                .iter()
                .enumerate()
                .filter(|(_, gadget)| {
                    gadget.event_type.as_deref() == Some("action")
                        && gadget.actor_id.as_deref() == Some(actor_id)
                        && gadget
                            .name
                            .as_deref()
                            .is_some_and(|name| normalized_gadget_name(name) == "adrenalsurge")
                        && gadget.timestamp.is_some_and(|action_time| {
                            action_time <= timestamp && timestamp - action_time <= 3.0
                        })
                })
                .max_by(|(_, left), (_, right)| {
                    left.timestamp
                        .unwrap_or_default()
                        .total_cmp(&right.timestamp.unwrap_or_default())
                })
                .map(|(index, _)| index)
        });
        if matching.is_some() {
            // Duplicate activity merged into existing action; keep UI clean.
        } else {
            gadgets.push(activity);
        }
    }
}

fn round_dataset_records<'a>(
    analysis: &'a MatchAnalysis,
    round_id: &str,
    file_name: &str,
) -> Vec<&'a RawRecord> {
    analysis
        .other_datasets
        .iter()
        .filter(|(path, _)| is_round_dataset(path, round_id, file_name))
        .flat_map(|(_, records)| records)
        .collect()
}

fn is_round_dataset(path: &str, round_id: &str, file_name: &str) -> bool {
    let path = Path::new(path);
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(file_name))
        && path.components().any(|component| {
            component
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(round_id)
        })
}

fn round_clock_at(analysis: &MatchAnalysis, round_id: &str, timestamp: f64) -> Option<String> {
    if !timestamp.is_finite() {
        return None;
    }
    round_dataset_records(analysis, round_id, "timer.csv")
        .into_iter()
        .filter_map(|record| {
            let record_timestamp = record.get_f64("t")?;
            let seconds = record.get_i64("seconds")?;
            (record_timestamp <= timestamp && seconds >= 0).then(|| {
                (
                    record_timestamp,
                    format!("{}:{:02}", seconds / 60, seconds % 60),
                )
            })
        })
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, clock)| clock)
}

fn raw_record_detail(record: &RawRecord, fields: &[&str]) -> Option<String> {
    join_detail(
        fields
            .iter()
            .filter_map(|field| record.get(field).map(|value| format!("{field}={value}"))),
    )
}

fn join_detail(fields: impl IntoIterator<Item = String>) -> Option<String> {
    let detail = fields.into_iter().collect::<Vec<_>>().join(" · ");
    (!detail.is_empty()).then_some(detail)
}

fn damage_breakdown(
    analysis: &MatchAnalysis,
    event: &CanonicalDamageEvent,
    source_player_id: &str,
) -> DamageBreakdown {
    let (weapon, source_kind) = resolved_damage_source(analysis, event, source_player_id);
    let has_weapon = source_kind.as_deref() == Some("weapon");
    let source_id = has_weapon
        .then(|| {
            weapon.as_deref().and_then(|weapon| {
                weapon_id_for_player(analysis, source_player_id, &event.round_id, weapon)
            })
        })
        .flatten();
    let source_icon_id = has_weapon
        .then(|| {
            weapon.as_deref().and_then(|weapon| {
                weapon_icon_id_for_player(analysis, source_player_id, &event.round_id, weapon)
            })
        })
        .flatten();
    let unique = event.deduplication_status == "unique";
    let mut locations = HitCounts::new();
    if unique {
        if let Some(location) = event.hit_region.as_deref().and_then(hit_location) {
            *locations.entry(location).or_insert(0) += 1;
        }
    }

    DamageBreakdown {
        amount: event.damage,
        hits: u32::from(unique),
        source: weapon,
        source_id: source_id.clone(),
        source_icon_id,
        source_kind,
        range: None,
        height: None,
        lethal: event.lethal,
        damage_type: event.cause.clone(),
        damage_class: event.damage_class.clone(),
        hit_locations: locations,
        event_id: Some(event.event_id.clone()),
        round_id: Some(event.round_id.clone()),
        damage_score_contribution: if event.deduplication_status == "unique"
            && event.damage.is_none()
            && event.damage_score_contribution == 0.0
        {
            None
        } else {
            Some(event.damage_score_contribution)
        },
        timestamp: event.timestamp,
        round_clock: event.round_clock.clone(),
        hit_zone: event.hit_zone.clone(),
        hit_region: event.hit_region.clone(),
        hit_side: event.hit_side.clone(),
        cause: event.cause.clone(),
        attribution_confidence: Some(event.attribution_confidence.as_str().to_string()),
        attribution_method: Some(event.attribution_method.clone()),
        deduplication_status: Some(event.deduplication_status.clone()),
        health_after_hit: event.health_after_hit,
        health_validation: Some(event.health_validation.clone()),
        inferred_headshot: event.inferred_headshot,
        x: event.x,
        y: event.y,
        z: event.z,
        attacker_id: event.attacker_id.clone(),
        victim_id: Some(event.victim_id.clone()),
        source_file: Some(event.source_file.clone()),
        source_row: Some(event.source_row),
        weapon_id: source_id,
    }
}

/// Resolves only names evidenced by the export. Wound rows sometimes omit the
/// weapon, but the corresponding `shots.csv` rows retain it. A nearby shot is
/// usable only when every candidate in the short event window agrees.
fn resolved_damage_weapon(
    analysis: &MatchAnalysis,
    event: &CanonicalDamageEvent,
    source_player_id: &str,
) -> Option<String> {
    if let Some(weapon) = event
        .weapon
        .as_deref()
        .filter(|name| !name.trim().is_empty())
    {
        return Some(weapon_display_name_for_player(
            analysis,
            source_player_id,
            &event.round_id,
            weapon,
        ));
    }

    let timestamp = event.timestamp?;
    let candidates: BTreeSet<_> = round_dataset_records(analysis, &event.round_id, "shots.csv")
        .into_iter()
        .filter(|record| record.get("player") == Some(source_player_id))
        .filter(|record| {
            record
                .get_f64("t")
                .is_some_and(|shot_time| (shot_time - timestamp).abs() <= 0.25)
        })
        .filter_map(|record| record.get("weapon"))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    (candidates.len() == 1)
        .then(|| candidates.into_iter().next())
        .flatten()
}

/// Resolves the damage source name and its kind. Gun hits keep kind `weapon`.
/// Gadget hits (explosions, fire, mines, grenades) use the export's weapon
/// name, or fall back to the gadget name from the round data and cause token.
fn resolved_damage_source(
    analysis: &MatchAnalysis,
    event: &CanonicalDamageEvent,
    source_player_id: &str,
) -> (Option<String>, Option<String>) {
    let cause = event
        .cause
        .as_deref()
        .map(str::trim)
        .filter(|cause| !cause.is_empty());
    let gadget_cause = cause.filter(|cause| {
        !cause.eq_ignore_ascii_case("bullet") && !cause.eq_ignore_ascii_case("overheal")
    });

    if let Some(cause) = gadget_cause {
        let named_weapon = event
            .weapon
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| {
                weapon_display_name_for_player(analysis, source_player_id, &event.round_id, name)
            });
        let name = named_weapon
            .or_else(|| nearby_gadget_display_name(analysis, event, source_player_id, cause))
            .or_else(|| gadget_display_name_for_cause(cause));
        return (name, Some("gadget".to_string()));
    }

    if let Some(name) = resolved_damage_weapon(analysis, event, source_player_id) {
        let kind = if is_gadget_name(&name) {
            "gadget"
        } else {
            "weapon"
        };
        return (Some(name), Some(kind.to_string()));
    }

    let fallback = cause
        .and_then(gadget_display_name_for_cause)
        .or_else(|| nearby_gadget_display_name(analysis, event, source_player_id, ""));
    match fallback {
        Some(name) => (Some(name), Some("gadget".to_string())),
        None => (None, None),
    }
}

fn normalized_name_matches_cause(name: &str, cause: &str) -> bool {
    let cause_key = normalized_gadget_name(cause);
    let name_key = normalized_gadget_name(name);
    !cause_key.is_empty()
        && !name_key.is_empty()
        && (name_key == cause_key
            || name_key.starts_with(&cause_key)
            || cause_key.starts_with(&name_key))
}

fn nearby_gadget_display_name(
    analysis: &MatchAnalysis,
    event: &CanonicalDamageEvent,
    source_player_id: &str,
    cause: &str,
) -> Option<String> {
    let matches_cause = |name: &str| {
        !cause.is_empty() && normalized_name_matches_cause(name, cause)
    };

    // Player loadout gadget names carry the official in-game spelling.
    if !source_player_id.is_empty() {
        if let Some(metadata) = analysis
            .players
            .get(source_player_id)
            .and_then(|player| player.round_metadata_by_round.get(&event.round_id))
        {
            for name in [
                metadata.primary_gadget.as_deref(),
                metadata.secondary_gadget.as_deref(),
                metadata.gadget_weapon.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if matches_cause(name) {
                    return Some(name.to_string());
                }
            }
        }
    }

    if let Some(timestamp) = event.timestamp {
        // Blasts near the hit name the gadget that detonated.
        let blast_name = round_dataset_records(analysis, &event.round_id, "blasts.csv")
            .into_iter()
            .filter(|record| {
                source_player_id.is_empty() || record.get("player") == Some(source_player_id)
            })
            .filter_map(|record| {
                let name = clean_gadget_name(record.get("gadget"))?;
                if !matches_cause(&name) {
                    return None;
                }
                let time = record.get_f64("t")?;
                ((time - timestamp).abs() <= 2.0).then_some((time, name))
            })
            .min_by(|left, right| {
                (left.0 - timestamp)
                    .abs()
                    .total_cmp(&(right.0 - timestamp).abs())
            })
            .map(|(_, name)| name);
        if blast_name.is_some() {
            return blast_name;
        }

        // Actions show which gadget the player used shortly before the hit.
        let action_name = analysis
            .actions
            .iter()
            .filter(|action| {
                action.round_id.as_deref() == Some(event.round_id.as_str())
                    && !source_player_id.is_empty()
                    && action.player_id.as_deref() == Some(source_player_id)
            })
            .filter_map(|action| {
                let name = clean_gadget_name(action.item.as_deref())?;
                if !matches_cause(&name) {
                    return None;
                }
                let time = action.timestamp?;
                (time <= timestamp + 0.5 && timestamp - time <= 20.0).then_some((time, name))
            })
            .max_by(|left, right| left.0.total_cmp(&right.0))
            .map(|(_, name)| name);
        if action_name.is_some() {
            return action_name;
        }
    }

    if !source_player_id.is_empty() {
        let weapon_name = round_dataset_records(analysis, &event.round_id, "weapons.csv")
            .into_iter()
            .filter(|record| record.get("player") == Some(source_player_id))
            .filter_map(|record| {
                let name = clean_gadget_name(record.get("weapon"))?;
                matches_cause(&name).then_some(name)
            })
            .next();
        if weapon_name.is_some() {
            return weapon_name;
        }
    }

    None
}

fn gadget_display_name_for_cause(cause: &str) -> Option<String> {
    let normalized = normalized_gadget_name(cause);
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "bullet" | "overheal" | "unknown" | "other"
        )
    {
        return None;
    }
    let canonical = match normalized.as_str() {
        "impactgrenade" => "Impact Grenade",
        "impactempgrenade" => "Impact EMP Grenade",
        "nitrocell" => "Nitro Cell",
        "razorbloom" | "razorbloomshell" => "Razorbloom Shell",
        "frag" | "fraggrenade" | "fragmentgrenade" => "Frag Grenade",
        "gu" | "gumine" => "GU Mine",
        "barbedwire" => "Barbed Wire",
        "claymore" => "Claymore",
        "smokegrenade" => "Smoke Grenade",
        "stungrenade" => "Stun Grenade",
        "empgrenade" => "EMP Grenade",
        "breachcharge" => "Breach Charge",
        "hardbreachcharge" => "Hard Breach Charge",
        "volcanicanister" | "volcncanister" => "Volcán Canister",
        "fire" => "Fire",
        "explosive" | "gadgetblast" => "Explosive",
        "c4" | "tnt" => "C4",
        _ => return Some(prettify_gadget_token(cause)),
    };
    Some(canonical.to_string())
}

fn prettify_gadget_token(value: &str) -> String {
    value
        .split(|character: char| character == '_' || character == '-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_gadget_name(name: &str) -> bool {
    let normalized = normalized_gadget_name(name);
    matches!(
        normalized.as_str(),
        "explosion"
            | "explosive"
            | "nitrocell"
            | "razorbloomshell"
            | "impactgrenade"
            | "impactempgrenade"
            | "fraggrenade"
            | "fragmentgrenade"
            | "gu"
            | "gumine"
            | "barbedwire"
            | "claymore"
            | "smokegrenade"
            | "stungrenade"
            | "empgrenade"
            | "breachcharge"
            | "hardbreachcharge"
            | "volcanicanister"
            | "volcncanister"
            | "fire"
            | "c4"
    )
}

fn sum_damage(events: &[&CanonicalDamageEvent]) -> Option<f64> {
    let has_unique = events
        .iter()
        .any(|event| event.deduplication_status == "unique");
    let has_unknown_unique = events.iter().any(|event| {
        event.deduplication_status == "unique"
            && event.damage.is_none()
            && event.damage_score_contribution == 0.0
    });
    if !has_unique || has_unknown_unique {
        return None;
    }

    Some(
        events
            .iter()
            .map(|event| event.damage_score_contribution)
            .sum(),
    )
}

fn hit_counts<'a>(events: impl Iterator<Item = &'a CanonicalDamageEvent>) -> HitCounts {
    let mut counts = HitCounts::new();
    for event in events.filter(|event| event.deduplication_status == "unique") {
        if let Some(location) = event.hit_region.as_deref().and_then(hit_location) {
            *counts.entry(location).or_insert(0) += 1;
        }
    }
    counts
}

fn hit_location(region: &str) -> Option<HitLocation> {
    match region.to_ascii_lowercase().as_str() {
        "head" => Some(HitLocation::Head),
        "torso" | "upper_torso" | "lower_torso" | "pelvis" => Some(HitLocation::Torso),
        "left_arm" => Some(HitLocation::LeftArm),
        "right_arm" => Some(HitLocation::RightArm),
        "left_leg" | "left_thigh" | "left_foot" => Some(HitLocation::LeftLeg),
        "right_leg" | "right_thigh" | "right_foot" => Some(HitLocation::RightLeg),
        _ => None,
    }
}

fn lethal_location<'a>(
    events: impl Iterator<Item = &'a CanonicalDamageEvent>,
) -> Option<HitLocation> {
    events
        .filter(|event| event.deduplication_status == "unique" && event.lethal == Some(true))
        .find_map(|event| event.hit_region.as_deref().and_then(hit_location))
}

fn damage_types<'a>(events: impl Iterator<Item = &'a CanonicalDamageEvent>) -> Vec<String> {
    events
        .filter(|event| event.deduplication_status == "unique")
        .filter_map(|event| event.cause.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn all_player_ids(analysis: &MatchAnalysis) -> BTreeSet<String> {
    let mut player_ids: BTreeSet<String> = analysis.players.keys().cloned().collect();
    player_ids.extend(
        analysis
            .player_stats
            .iter()
            .map(|stats| stats.player_id.clone()),
    );
    for event in &analysis.damage_events {
        if let Some(attacker_id) = &event.attacker_id {
            player_ids.insert(attacker_id.clone());
        }
        player_ids.insert(event.victim_id.clone());
    }
    for event in &analysis.kill_events {
        if let Some(killer_id) = &event.killer_id {
            player_ids.insert(killer_id.clone());
        }
        player_ids.insert(event.victim_id.clone());
    }
    player_ids
}

fn player_name(analysis: &MatchAnalysis, player_id: &str) -> Option<String> {
    analysis
        .players
        .get(player_id)
        .map(|player| player.display_name.as_str())
        .filter(|name| !name.is_empty() && *name != "Unknown")
        .map(str::to_string)
}

fn player_team(analysis: &MatchAnalysis, player_id: &str, round_id: &str) -> Option<String> {
    analysis.players.get(player_id).and_then(|player| {
        player
            .round_metadata_by_round
            .get(round_id)
            .and_then(|metadata| metadata.team.clone())
            .or_else(|| player.team.clone())
    })
}

fn player_operator(analysis: &MatchAnalysis, player_id: &str, round_id: &str) -> Option<String> {
    analysis.players.get(player_id).and_then(|player| {
        player
            .round_metadata_by_round
            .get(round_id)
            .and_then(|metadata| metadata.operator.clone())
            .or_else(|| player.operators_by_round.get(round_id).cloned())
    })
}

fn team_name(analysis: &MatchAnalysis, team_id: &str) -> Option<String> {
    let index = team_id.parse::<usize>().ok()?;
    analysis.team_names.as_ref()?.get(index).cloned()
}

fn team_color(
    analysis: &MatchAnalysis,
    player_id: &str,
    round_id: &str,
    local_player_id: Option<&str>,
) -> Option<String> {
    let local_team = local_player_id.and_then(|id| player_team(analysis, id, round_id));
    let player_team = player_team(analysis, player_id, round_id);
    match (local_team.as_deref(), player_team.as_deref()) {
        (Some(local), Some(player)) if local == player => Some("blue".to_string()),
        (Some(_), Some(_)) => Some("orange".to_string()),
        _ => None,
    }
}

fn weapon_id_for_player(
    analysis: &MatchAnalysis,
    player_id: &str,
    round_id: &str,
    weapon: &str,
) -> Option<String> {
    let matching_ids = analysis
        .other_datasets
        .iter()
        .filter(|(path, _)| is_round_dataset(path, round_id, "weapons.csv"))
        .flat_map(|(_, records)| records)
        .filter(|record| record.get("player") == Some(player_id))
        .filter(|record| {
            record
                .get("weapon")
                .is_some_and(|name| same_weapon_name(name, weapon))
        })
        .filter_map(|record| record.get("weapon_id").map(str::to_string))
        .collect::<BTreeSet<_>>();
    if !matching_ids.is_empty() {
        return (matching_ids.len() == 1)
            .then(|| matching_ids.into_iter().next())
            .flatten();
    }

    let metadata = analysis
        .players
        .get(player_id)?
        .round_metadata_by_round
        .get(round_id)?;
    let matching_ids = [
        (
            metadata.primary_weapon.as_deref(),
            metadata.primary_weapon_id.as_deref(),
        ),
        (
            metadata.secondary_weapon.as_deref(),
            metadata.secondary_weapon_id.as_deref(),
        ),
        (
            metadata.gadget_weapon.as_deref(),
            metadata.gadget_weapon_id.as_deref(),
        ),
    ]
    .into_iter()
    .filter_map(|(name, id)| {
        name.filter(|name| same_weapon_name(name, weapon))
            .and(id)
            .map(str::to_string)
    })
    .collect::<BTreeSet<_>>();
    (matching_ids.len() == 1)
        .then(|| matching_ids.into_iter().next())
        .flatten()
}

fn weapon_icon_id_for_player(
    analysis: &MatchAnalysis,
    player_id: &str,
    round_id: &str,
    weapon: &str,
) -> Option<String> {
    let matching_icons: BTreeSet<_> = round_dataset_records(analysis, round_id, "weapons.csv")
        .into_iter()
        .filter(|record| record.get("player") == Some(player_id))
        .filter(|record| {
            record
                .get("weapon")
                .is_some_and(|name| same_weapon_name(name, weapon))
        })
        .filter_map(|record| record.get("small_icon").map(str::to_string))
        .collect();
    (matching_icons.len() == 1)
        .then(|| matching_icons.into_iter().next())
        .flatten()
}

fn weapon_display_name_for_player(
    analysis: &MatchAnalysis,
    player_id: &str,
    round_id: &str,
    weapon: &str,
) -> String {
    let matching_names = analysis
        .other_datasets
        .iter()
        .filter(|(path, _)| is_round_dataset(path, round_id, "weapons.csv"))
        .flat_map(|(_, records)| records)
        .filter(|record| record.get("player") == Some(player_id))
        .filter_map(|record| {
            record
                .get("weapon")
                .filter(|name| same_weapon_name(name, weapon))
                .map(str::to_string)
        })
        .collect::<BTreeSet<_>>();
    if matching_names.len() == 1 {
        return matching_names
            .into_iter()
            .next()
            .unwrap_or_else(|| weapon.to_string());
    }

    if let Some(metadata) = analysis
        .players
        .get(player_id)
        .and_then(|player| player.round_metadata_by_round.get(round_id))
    {
        for name in [
            metadata.primary_weapon.as_deref(),
            metadata.secondary_weapon.as_deref(),
            metadata.gadget_weapon.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if same_weapon_name(name, weapon) {
                return name.to_string();
            }
        }
    }
    weapon.to_string()
}

fn same_weapon_name(left: &str, right: &str) -> bool {
    let left = weapon_key(left);
    !left.is_empty() && left == weapon_key(right)
}

fn weapon_key(weapon: &str) -> String {
    weapon
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn player_round_metadata(analysis: &MatchAnalysis) -> Vec<PlayerRoundMetadataReport> {
    let mut metadata: Vec<PlayerRoundMetadataReport> = analysis
        .players
        .values()
        .flat_map(|player| {
            player
                .round_metadata_by_round
                .iter()
                .map(move |(round_id, round)| PlayerRoundMetadataReport {
                    round_id: round_id.clone(),
                    player_id: player.player_id.clone(),
                    player_name: player_name(analysis, &player.player_id),
                    profile_id: player.profile_id.clone(),
                    account_id: player.account_id.clone(),
                    team: round.team.clone(),
                    side: round.side.clone(),
                    operator: round.operator.clone(),
                    portrait_id: round.portrait_id.clone(),
                    primary_weapon_id: round.primary_weapon_id.clone(),
                    primary_weapon: round.primary_weapon.clone(),
                    secondary_weapon_id: round.secondary_weapon_id.clone(),
                    secondary_weapon: round.secondary_weapon.clone(),
                    primary_gadget_id: round.primary_gadget_id.clone(),
                    primary_gadget: round.primary_gadget.clone(),
                    secondary_gadget_id: round.secondary_gadget_id.clone(),
                    secondary_gadget: round.secondary_gadget.clone(),
                    gadget_weapon_id: round.gadget_weapon_id.clone(),
                    gadget_weapon: round.gadget_weapon.clone(),
                })
        })
        .collect();
    metadata.sort_by(|left, right| {
        (&left.round_id, &left.player_id).cmp(&(&right.round_id, &right.player_id))
    });
    metadata
}

fn round_duration(summary: &RoundSummary) -> Option<f64> {
    let duration = summary.preparation_phase_duration?
        + summary.action_phase_duration?
        + summary.end_phase_duration?;
    (duration.is_finite() && duration > 0.0).then_some(duration)
}

fn timeline_x(timestamp: Option<f64>, duration: Option<f64>) -> Option<f64> {
    let timestamp = timestamp?;
    let duration = duration?;
    if !timestamp.is_finite() || duration <= 0.0 {
        return None;
    }
    Some((timestamp / duration * 100.0).clamp(0.0, 100.0))
}

fn replay_event_report(event: &ReplayEvent) -> ReplayEventReport {
    ReplayEventReport {
        timestamp: event.timestamp,
        round_clock: event.round_clock.clone(),
        event_type: event.event_type.clone(),
        player_id: event.player_id.clone(),
        target_id: event.target_id.clone(),
        detail: event.detail.clone(),
        weapon: event.weapon.clone(),
        weapon_id: event.weapon_id.clone(),
        headshot: event.headshot,
        confidence: event.confidence.clone(),
        source_file: event.source_file.clone(),
        source_row: event.source_row,
    }
}

fn replay_action_report(action: &ReplayAction) -> ReplayActionReport {
    ReplayActionReport {
        timestamp: action.timestamp,
        player_id: action.player_id.clone(),
        action: action.action.clone(),
        phase: action.phase.clone(),
        item_id: action.item_id.clone(),
        item: action.item.clone(),
        ability_ammo: action.ability_ammo.clone(),
        ability_charge: action.ability_charge.clone(),
        tablet: action.tablet.clone(),
        source_file: action.source_file.clone(),
        source_row: action.source_row,
    }
}

fn replay_kill_report(analysis: &MatchAnalysis, event: &CanonicalKillEvent) -> ReplayKillReport {
    let killer_id = kill_actor(event);
    let weapon = replay_kill_weapon(analysis, event);
    let weapon_id = killer_id.and_then(|id| {
        weapon
            .as_deref()
            .and_then(|name| weapon_id_for_player(analysis, id, &event.round_id, name))
    });
    ReplayKillReport {
        timestamp: event.timestamp,
        round_clock: event.round_clock.clone(),
        killer_id: event.killer_id.clone(),
        killer_name: event.killer_name.clone(),
        victim_id: event.victim_id.clone(),
        victim_name: event.victim_name.clone(),
        credited_to: event.credited_to.clone(),
        weapon,
        weapon_id,
        damage: event.damage,
        weapon_slot: event.weapon_slot.clone(),
        kill_type: event.kill_type.clone(),
        headshot: event.headshot,
        lethal: event.lethal,
        inferred_headshot: event.inferred_headshot,
        exporter_confidence: event.exporter_confidence.clone(),
        attribution_method: event.attribution_method.clone(),
        killer_operator: event.killer_operator.clone(),
        victim_operator: event.victim_operator.clone(),
        distance: event.distance,
        killer_x: event.killer_x,
        killer_y: event.killer_y,
        killer_z: event.killer_z,
        victim_x: event.victim_x,
        victim_y: event.victim_y,
        victim_z: event.victim_z,
        killer_room: event.killer_room.clone(),
        victim_room: event.victim_room.clone(),
        hit_zone: event.hit_zone.clone(),
        hit_region: event.hit_region.clone(),
        hit_side: event.hit_side.clone(),
        damage_class: event.damage_class.clone(),
        cause: event.cause.clone(),
        killer_rappel: event.killer_rappel,
        victim_rappel: event.victim_rappel,
        traded: event.traded,
        delay: event.delay,
        source_file: event.source_file.clone(),
        source_row: event.source_row,
    }
}

fn replay_blast_report(blast: &ReplayBlast) -> ReplayBlastReport {
    ReplayBlastReport {
        timestamp: blast.timestamp,
        effect: blast.effect.clone(),
        gadget: blast.gadget.clone(),
        destroys: blast.destroys.clone(),
        player_id: blast.player_id.clone(),
        player_by: blast.player_by.clone(),
        x: blast.x,
        y: blast.y,
        z: blast.z,
        surface: blast.surface.clone(),
        hits: blast.hits.clone(),
        source_file: blast.source_file.clone(),
        source_row: blast.source_row,
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, path::Path};

    use r6_processor::{
        analysis::{analyze_export, MatchAnalysis},
        discovery::discover_export_files,
        models::{
            AttributionConfidence, CanonicalDamageEvent, CanonicalKillEvent, HealthRecord,
            PlayerIdentity, PlayerRoundMetadata, PlayerStats, RawRecord, ReplayAction, ReplayBlast,
            ReplayEvent, RoundSummary, ValidationReport,
        },
    };

    use super::*;

    fn raw_record(source_file: &str, row_number: usize, fields: &[(&str, &str)]) -> RawRecord {
        RawRecord {
            source_file: source_file.to_string(),
            row_number,
            fields: fields
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        }
    }

    fn test_player(player_id: &str, team: &str, operator: &str) -> PlayerIdentity {
        let metadata = PlayerRoundMetadata {
            team: Some(team.to_string()),
            side: None,
            operator: Some(operator.to_string()),
            portrait_id: Some(format!("portrait-{player_id}")),
            primary_weapon_id: Some("weapon-a".to_string()),
            primary_weapon: Some("MP5".to_string()),
            secondary_weapon_id: None,
            secondary_weapon: None,
            primary_gadget_id: Some("gadget-a".to_string()),
            primary_gadget: Some("Impact Grenade".to_string()),
            secondary_gadget_id: None,
            secondary_gadget: None,
            gadget_weapon_id: None,
            gadget_weapon: None,
        };
        let mut round_two_metadata = metadata.clone();
        if player_id == "local" {
            round_two_metadata.operator = Some("SLEDGE".to_string());
        }
        PlayerIdentity {
            match_id: "match-1".to_string(),
            player_id: player_id.to_string(),
            display_name: player_id.to_string(),
            profile_id: None,
            account_id: None,
            team: Some(team.to_string()),
            side: None,
            operators_by_round: HashMap::from([
                ("round-01".to_string(), operator.to_string()),
                (
                    "round-02".to_string(),
                    round_two_metadata.operator.clone().unwrap(),
                ),
            ]),
            round_metadata_by_round: HashMap::from([
                ("round-01".to_string(), metadata.clone()),
                ("round-02".to_string(), round_two_metadata),
            ]),
            rounds_played: vec!["round-01".to_string(), "round-02".to_string()],
            source_files: vec!["players.csv".to_string()],
        }
    }

    fn test_damage(
        event_id: &str,
        round_id: &str,
        attacker_id: Option<&str>,
        victim_id: &str,
        timestamp: f64,
        clock: &str,
        damage: Option<f64>,
        contribution: f64,
        weapon: Option<&str>,
        region: Option<&str>,
        lethal: Option<bool>,
        status: &str,
        row: usize,
    ) -> CanonicalDamageEvent {
        CanonicalDamageEvent {
            event_id: event_id.to_string(),
            match_id: "match-1".to_string(),
            round_id: round_id.to_string(),
            timestamp: Some(timestamp),
            round_clock: Some(clock.to_string()),
            attacker_id: attacker_id.map(str::to_string),
            attacker_name: attacker_id.map(str::to_string),
            victim_id: victim_id.to_string(),
            victim_name: Some(victim_id.to_string()),
            weapon: weapon.map(str::to_string),
            damage,
            damage_score_contribution: contribution,
            health_after_hit: None,
            lethal,
            hit_zone: region.map(str::to_string),
            hit_region: region.map(str::to_string),
            hit_side: None,
            damage_class: Some("bullet".to_string()),
            cause: Some("bullet".to_string()),
            x: None,
            y: None,
            z: None,
            inferred_headshot: false,
            attribution_confidence: if attacker_id.is_some() {
                AttributionConfidence::Observed
            } else {
                AttributionConfidence::Unknown
            },
            attribution_method: "test-source".to_string(),
            health_validation: "unavailable".to_string(),
            deduplication_status: status.to_string(),
            source_file: "round-01/wounds.csv".to_string(),
            source_row: row,
        }
    }

    fn test_analysis() -> MatchAnalysis {
        let local = test_player("local", "0", "ASH");
        let enemy = test_player("enemy", "1", "SMOKE");
        let damage_events = vec![
            test_damage(
                "d1",
                "round-01",
                Some("local"),
                "enemy",
                10.0,
                "2:50",
                Some(22.75),
                22.75,
                Some("MP5"),
                Some("head"),
                Some(false),
                "unique",
                2,
            ),
            test_damage(
                "d2",
                "round-01",
                Some("enemy"),
                "local",
                12.0,
                "2:48",
                Some(10.5),
                10.5,
                None,
                Some("upper_torso"),
                None,
                "unique",
                3,
            ),
            test_damage(
                "d1-duplicate",
                "round-01",
                Some("local"),
                "enemy",
                10.0,
                "2:50",
                Some(22.75),
                0.0,
                Some("MP5"),
                Some("head"),
                Some(false),
                "duplicate_candidate",
                4,
            ),
            test_damage(
                "d3",
                "round-02",
                Some("local"),
                "enemy",
                60.0,
                "2:00",
                Some(4.25),
                4.25,
                Some("MP5"),
                Some("torso"),
                Some(true),
                "unique",
                5,
            ),
        ];
        let kill_events = vec![CanonicalKillEvent {
            match_id: "match-1".to_string(),
            round_id: "round-01".to_string(),
            timestamp: Some(11.5),
            round_clock: Some("2:48".to_string()),
            killer_id: Some("local".to_string()),
            killer_name: Some("local".to_string()),
            victim_id: "enemy".to_string(),
            victim_name: Some("enemy".to_string()),
            credited_to: Some("local".to_string()),
            weapon: Some("MP5".to_string()),
            damage: None,
            weapon_slot: Some("primary".to_string()),
            kill_type: Some("headshot".to_string()),
            headshot: Some(true),
            lethal: None,
            inferred_headshot: false,
            exporter_confidence: Some("observed".to_string()),
            attribution_method: None,
            killer_operator: Some("ASH".to_string()),
            victim_operator: Some("SMOKE".to_string()),
            distance: Some(12.5),
            killer_x: None,
            killer_y: None,
            killer_z: None,
            victim_x: None,
            victim_y: None,
            victim_z: None,
            killer_room: Some("Hallway".to_string()),
            victim_room: Some("Office".to_string()),
            hit_zone: Some("head".to_string()),
            hit_region: Some("head".to_string()),
            hit_side: Some("front".to_string()),
            damage_class: Some("bullet".to_string()),
            cause: None,
            killer_rappel: None,
            victim_rappel: None,
            traded: Some(false),
            delay: None,
            source_file: "round-01/kills.csv".to_string(),
            source_row: 2,
        }];
        MatchAnalysis {
            match_id: "match-1".to_string(),
            recorded_by_player: Some("local".to_string()),
            team_names: Some(vec!["ENEMY TEAM".to_string(), "YOUR TEAM".to_string()]),
            mode: Some("Bomb".to_string()),
            game_version: Some("test-version".to_string()),
            season: Some("test-season".to_string()),
            map: Some("Test Map".to_string()),
            players: BTreeMap::from([("local".to_string(), local), ("enemy".to_string(), enemy)]),
            rounds: vec![
                RoundSummary {
                    match_id: "match-1".to_string(),
                    round_id: "round-01".to_string(),
                    round_number: Some(1),
                    mode: Some("Bomb".to_string()),
                    preparation_phase_duration: Some(45.0),
                    action_phase_duration: Some(180.0),
                    end_phase_duration: Some(3.0),
                    plant_timestamp: Some(100.0),
                    plant_clock: Some("1:50".to_string()),
                    map: Some("Test Map".to_string()),
                    game_version: Some("test-version".to_string()),
                    season: Some("test-season".to_string()),
                    damage_events: 3,
                    kills: 1,
                    players_count: 2,
                },
                RoundSummary {
                    match_id: "match-1".to_string(),
                    round_id: "round-02".to_string(),
                    round_number: Some(2),
                    mode: Some("Bomb".to_string()),
                    preparation_phase_duration: Some(45.0),
                    action_phase_duration: Some(180.0),
                    end_phase_duration: Some(3.0),
                    plant_timestamp: None,
                    plant_clock: None,
                    map: Some("Test Map".to_string()),
                    game_version: Some("test-version".to_string()),
                    season: Some("test-season".to_string()),
                    damage_events: 1,
                    kills: 0,
                    players_count: 2,
                },
            ],
            damage_events,
            kill_events,
            health_records: vec![
                HealthRecord {
                    match_id: "match-1".to_string(),
                    round_id: "round-01".to_string(),
                    timestamp: Some(10.5),
                    player_id: "local".to_string(),
                    health: Some(88.25),
                    max_health: Some(100.0),
                    state: Some("alive".to_string()),
                    cause: None,
                    by: None,
                    source_file: "round-01/health.csv".to_string(),
                    source_row: 2,
                },
                HealthRecord {
                    match_id: "match-1".to_string(),
                    round_id: "round-01".to_string(),
                    timestamp: Some(10.5),
                    player_id: "enemy".to_string(),
                    health: Some(77.25),
                    max_health: Some(100.0),
                    state: Some("alive".to_string()),
                    cause: None,
                    by: None,
                    source_file: "round-01/health.csv".to_string(),
                    source_row: 3,
                },
                HealthRecord {
                    match_id: "match-1".to_string(),
                    round_id: "round-01".to_string(),
                    timestamp: Some(12.0),
                    player_id: "local".to_string(),
                    health: Some(88.25),
                    max_health: Some(100.0),
                    state: Some("alive".to_string()),
                    cause: None,
                    by: None,
                    source_file: "round-01/health.csv".to_string(),
                    source_row: 4,
                },
            ],
            health_discrepancies: Vec::new(),
            player_stats: vec![
                PlayerStats {
                    match_id: "match-1".to_string(),
                    player_id: "local".to_string(),
                    player_name: "local".to_string(),
                    team: Some("0".to_string()),
                    rounds_played: 2,
                    kills: 1,
                    deaths: 0,
                    assists: None,
                    headshots: 1,
                    headshot_percentage: Some(100.0),
                    damage_dealt: 40.0,
                    damage_received: 10.5,
                    average_damage_per_round: Some(20.0),
                    average_kills_per_round: Some(0.5),
                    first_kills: None,
                    first_deaths: None,
                    plants: None,
                    defuses: None,
                    revives: None,
                    unknown_events: 0,
                },
                PlayerStats {
                    match_id: "match-1".to_string(),
                    player_id: "enemy".to_string(),
                    player_name: "enemy".to_string(),
                    team: Some("1".to_string()),
                    rounds_played: 2,
                    kills: 0,
                    deaths: 1,
                    assists: None,
                    headshots: 0,
                    headshot_percentage: None,
                    damage_dealt: 10.5,
                    damage_received: 40.0,
                    average_damage_per_round: Some(5.25),
                    average_kills_per_round: Some(0.0),
                    first_kills: None,
                    first_deaths: None,
                    plants: None,
                    defuses: None,
                    revives: None,
                    unknown_events: 0,
                },
            ],
            events: vec![ReplayEvent {
                round_id: Some("round-01".to_string()),
                timestamp: Some(10.25),
                round_clock: Some("2:50".to_string()),
                event_type: Some("spotted".to_string()),
                player_id: Some("local".to_string()),
                target_id: Some("enemy".to_string()),
                detail: Some("spotted".to_string()),
                weapon: None,
                weapon_id: None,
                headshot: None,
                confidence: Some("observed".to_string()),
                source_file: "round-01/events.csv".to_string(),
                source_row: 2,
            }],
            actions: vec![ReplayAction {
                round_id: Some("round-01".to_string()),
                timestamp: Some(20.0),
                player_id: Some("local".to_string()),
                action: Some("throw".to_string()),
                phase: Some("action".to_string()),
                item_id: Some("gadget-a".to_string()),
                item: Some("Impact Grenade".to_string()),
                ability_ammo: Some("1".to_string()),
                ability_charge: None,
                tablet: None,
                source_file: "round-01/actions.csv".to_string(),
                source_row: 2,
            }],
            blasts: vec![ReplayBlast {
                round_id: Some("round-01".to_string()),
                timestamp: Some(21.0),
                effect: Some("detonate".to_string()),
                gadget: Some("Nitro Cell".to_string()),
                destroys: None,
                player_id: None,
                player_by: Some("enemy".to_string()),
                x: Some(1.0),
                y: Some(2.0),
                z: Some(3.0),
                surface: Some("concrete".to_string()),
                hits: None,
                source_file: "round-01/blasts.csv".to_string(),
                source_row: 2,
            }],
            other_datasets: HashMap::new(),
            raw_json: HashMap::new(),
            validation: ValidationReport {
                match_id: "match-1".to_string(),
                discovered_rounds: 2,
                discovered_players: 2,
                parsed_files: 0,
                parsed_records: 0,
                malformed_records: 0,
                missing_player_identities: 0,
                unknown_hit_regions: 0,
                unattributed_wounds: 0,
                inferred_headshots: 0,
                duplicate_candidates: 1,
                health_discrepancies: 0,
                missing_source_files: 0,
                exporter_warnings: Vec::new(),
                season_warnings: Vec::new(),
            },
        }
    }

    #[test]
    fn maps_identities_teams_rounds_and_deduplicated_totals() {
        let analysis = test_analysis();
        let report = adapt_match_analysis(&analysis, "round-01").unwrap();

        assert_eq!(report.match_id, "match-1");
        assert_eq!(report.current_round_id, "round-01");
        assert_eq!(report.local_player_id.as_deref(), Some("local"));
        assert_eq!(report.local_player.as_deref(), Some("local"));
        assert_eq!(report.game_version.as_deref(), Some("test-version"));
        assert_eq!(report.season.as_deref(), Some("test-season"));
        assert_eq!(report.teams.len(), 2);
        assert_eq!(report.teams[0].color.as_deref(), Some("blue"));
        assert_eq!(report.teams[0].label.as_deref(), Some("YOUR TEAM"));
        assert_eq!(report.player_round_metadata.len(), 4);

        let local = report.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        assert_eq!(local.operator.as_deref(), Some("ASH"));
        assert_eq!(local.dealt, Some(22.75));
        assert_eq!(local.taken, Some(10.5));
        assert_eq!(local.kills, Some(1));
        assert_eq!(local.deaths, Some(0));
        assert_eq!(local.avg, Some(13.5));
        assert_eq!(local.health, Some(88.25));
        assert_eq!(local.health_state.as_deref(), Some("alive"));
        assert_eq!(local.hits.get(&HitLocation::Head), Some(&1));
        assert_eq!(local.outgoing_damage.len(), 2);
        assert_eq!(
            local.outgoing_damage[1].damage_score_contribution,
            Some(0.0)
        );
        assert_eq!(
            local.outgoing_damage[1].deduplication_status.as_deref(),
            Some("duplicate_candidate")
        );
        assert_eq!(
            local.outgoing_damage[0].attribution_method.as_deref(),
            Some("test-source")
        );
        assert_eq!(local.outgoing_damage[0].source_row, Some(2));
        assert_eq!(local.incoming_damage[0].amount, Some(10.5));
        assert_eq!(local.incoming_damage[0].source, None);
        assert_eq!(local.incoming_damage[0].lethal, None);
        assert_eq!(
            local.incoming_damage[0].round_clock.as_deref(),
            Some("2:48")
        );
        assert_eq!(
            local.incoming_damage[0].hit_region.as_deref(),
            Some("upper_torso")
        );

        let first_round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        assert_eq!(first_round.number, Some(1));
        assert_eq!(first_round.plant_timestamp, Some(100.0));
        assert_eq!(first_round.health_records.len(), 3);
        assert_eq!(first_round.replay_events.len(), 1);
        assert_eq!(first_round.actions.len(), 1);
        assert_eq!(first_round.blasts.len(), 1);
        assert_eq!(first_round.kills.len(), 1);
        assert_eq!(first_round.kills[0].weapon.as_deref(), Some("MP5"));
        assert_eq!(first_round.kills[0].weapon_id.as_deref(), Some("weapon-a"));
        assert_eq!(first_round.kills[0].headshot, Some(true));
        assert!(first_round
            .gadgets
            .iter()
            .all(|gadget| gadget.damage.is_none()));
        assert!(first_round
            .timeline
            .iter()
            .any(|event| event.kind == "plant"));
        assert!(first_round
            .timeline
            .iter()
            .any(|event| { event.kind == "hit" && event.clock.as_deref() == Some("2:50") }));
        assert!(first_round
            .timeline
            .iter()
            .any(|event| event.kind == "kill" && event.timestamp == Some(11.5)));
        assert!(first_round
            .timeline
            .iter()
            .any(|event| { event.kind == "gadget" && event.timestamp == Some(20.0) }));

        let fight = first_round.fights.first().unwrap();
        assert_eq!(fight.opponent_id.as_deref(), Some("enemy"));
        assert_eq!(fight.outgoing, Some(22.75));
        assert_eq!(fight.incoming, Some(10.5));
        assert_eq!(fight.weapon.as_deref(), Some("MP5"));
        assert_eq!(fight.weapon_id.as_deref(), Some("weapon-a"));
        assert_eq!(fight.won, Some(true));
        assert_eq!(fight.your_hp, vec![88.25, 88.25]);
        assert_eq!(fight.enemy_hp, vec![77.25]);
        assert_eq!(fight.first_hit_timestamp, Some(10.0));
        assert_eq!(fight.hit_back_timestamp, Some(12.0));
        assert_eq!(fight.length_seconds, Some(2.0));
        assert_eq!(fight.survival_health, Some(88.25));
    }

    #[test]
    fn resolves_weapon_variants_from_round_weapon_data_without_confusing_event_ids() {
        let mut analysis = test_analysis();
        let make_weapon_record = |weapon_id: &str, weapon: &str| RawRecord {
            source_file: "round-01/weapons.csv".to_string(),
            row_number: 2,
            fields: HashMap::from([
                ("player".to_string(), "local".to_string()),
                ("slot".to_string(), "primary_weapon".to_string()),
                ("weapon_id".to_string(), weapon_id.to_string()),
                ("weapon".to_string(), weapon.to_string()),
                ("small_icon".to_string(), "123456789".to_string()),
            ]),
        };
        analysis.other_datasets.insert(
            "match-01/round-01/weapons.csv".to_string(),
            vec![make_weapon_record("387456849924", "MP5")],
        );
        analysis.other_datasets.insert(
            "match-01/round-02/weapons.csv".to_string(),
            vec![make_weapon_record("9876543210", "MP5")],
        );
        analysis.damage_events[0].weapon = Some("m-p5".to_string());
        analysis.damage_events[2].weapon = Some("MP-5".to_string());
        analysis.damage_events[3].weapon = Some("mp5".to_string());
        analysis.kill_events[0].weapon = Some("mp-5".to_string());
        analysis.events[0].event_type = Some("kill".to_string());
        analysis.events[0].weapon = Some("MP5".to_string());
        analysis.events[0].weapon_id = Some("1366019628".to_string());

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let first_round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        let fight = first_round.fights.first().unwrap();

        assert_eq!(fight.weapon.as_deref(), Some("MP5"));
        assert_eq!(fight.weapon_id.as_deref(), Some("387456849924"));
        assert_eq!(fight.outgoing_damage[0].source.as_deref(), Some("MP5"));
        assert_eq!(
            fight.outgoing_damage[0].source_id.as_deref(),
            Some("387456849924")
        );
        assert_eq!(
            fight.outgoing_damage[0].source_icon_id.as_deref(),
            Some("123456789"),
            "weapon icon IDs come from small_icon, not the loadout weapon ID"
        );
        assert_eq!(first_round.kills[0].weapon.as_deref(), Some("MP5"));
        assert_eq!(
            first_round.kills[0].weapon_id.as_deref(),
            Some("387456849924")
        );
        assert_eq!(
            first_round.replay_events[0].weapon_id.as_deref(),
            Some("1366019628"),
            "raw events.csv weapon IDs remain separate from loadout asset IDs"
        );

        let second_round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-02")
            .unwrap();
        assert_eq!(
            second_round.fights[0].weapon_id.as_deref(),
            Some("9876543210"),
            "weapon IDs are resolved from the matching round's weapons.csv"
        );
    }

    #[test]
    fn resolves_a_missing_damage_weapon_from_unambiguous_nearby_shots() {
        let mut analysis = test_analysis();
        analysis.damage_events[0].weapon = None;
        analysis.other_datasets.insert(
            "match-01/round-01/shots.csv".to_string(),
            vec![
                raw_record(
                    "match-01/round-01/shots.csv",
                    2,
                    &[("t", "9.92"), ("player", "local"), ("weapon", "MP5")],
                ),
                raw_record(
                    "match-01/round-01/shots.csv",
                    3,
                    &[("t", "10.04"), ("player", "local"), ("weapon", "MP5")],
                ),
            ],
        );

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let local = report.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        assert_eq!(local.outgoing_damage[0].source.as_deref(), Some("MP5"));
        assert_eq!(report.rounds[0].fights[0].weapon.as_deref(), Some("MP5"));

        analysis.other_datasets.insert(
            "match-01/round-01/shots.csv".to_string(),
            vec![
                raw_record(
                    "match-01/round-01/shots.csv",
                    2,
                    &[("t", "9.92"), ("player", "local"), ("weapon", "MP5")],
                ),
                raw_record(
                    "match-01/round-01/shots.csv",
                    3,
                    &[("t", "10.04"), ("player", "local"), ("weapon", "F2")],
                ),
            ],
        );
        let ambiguous = adapt_match_analysis(&analysis, "round-01").unwrap();
        let local = ambiguous.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        assert_eq!(local.outgoing_damage[0].source, None);
    }

    #[test]
    fn fight_uses_the_recorded_kill_weapon_when_damage_has_other_weapon_names() {
        let mut analysis = test_analysis();
        analysis.kill_events[0].weapon = Some("F2".to_string());
        analysis.damage_events.push(test_damage(
            "d4",
            "round-01",
            Some("local"),
            "enemy",
            10.5,
            "2:49",
            Some(4.0),
            4.0,
            Some("G8A1"),
            Some("torso"),
            Some(false),
            "unique",
            6,
        ));

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let fight = report.rounds[0].fights.first().unwrap();

        assert_eq!(fight.weapon.as_deref(), Some("F2"));
        assert_eq!(fight.weapon_id, None);
    }

    #[test]
    fn fight_death_comes_from_a_kill_event_not_a_full_damage_total() {
        let mut analysis = test_analysis();
        analysis.kill_events.clear();
        analysis.damage_events[0].lethal = Some(true);

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let fight = report.rounds[0].fights.first().unwrap();

        assert_eq!(fight.outgoing_lethal, None);
        assert_eq!(fight.incoming_lethal, None);
        assert_eq!(fight.won, None);
    }

    #[test]
    fn damaging_gadgets_get_a_source_name_and_gadget_kind() {
        let mut analysis = test_analysis();
        analysis.damage_events.push(test_damage(
            "d-gadget",
            "round-01",
            Some("local"),
            "enemy",
            11.0,
            "2:49",
            Some(5.0),
            5.0,
            None,
            Some("torso"),
            Some(false),
            "unique",
            7,
        ));
        let gadget_index = analysis.damage_events.len() - 1;
        analysis.damage_events[gadget_index].cause = Some("impact_grenade".to_string());

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let fight = report.rounds[0].fights.first().unwrap();
        let gadget = fight
            .outgoing_damage
            .iter()
            .find(|item| item.event_id.as_deref() == Some("d-gadget"))
            .unwrap();

        assert_eq!(gadget.source.as_deref(), Some("Impact Grenade"));
        assert_eq!(gadget.source_kind.as_deref(), Some("gadget"));
    }

    #[test]
    fn fight_shows_the_weapon_that_killed_the_player_who_died() {
        let mut analysis = test_analysis();
        // The local player hits the enemy with MP5, then the enemy kills the
        // local player with a P90.
        analysis.kill_events[0].killer_id = Some("enemy".to_string());
        analysis.kill_events[0].victim_id = "local".to_string();
        analysis.kill_events[0].credited_to = Some("enemy".to_string());
        analysis.kill_events[0].weapon = Some("P90".to_string());
        analysis.damage_events[1].weapon = Some("P90".to_string());
        analysis.damage_events[1].lethal = Some(true);
        analysis.other_datasets.insert(
            "match-01/round-01/weapons.csv".to_string(),
            vec![raw_record(
                "match-01/round-01/weapons.csv",
                2,
                &[
                    ("player", "enemy"),
                    ("slot", "primary_weapon"),
                    ("weapon_id", "p90-weapon-id"),
                    ("weapon", "P90"),
                ],
            )],
        );

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let fight = report.rounds[0].fights.first().unwrap();

        assert_eq!(fight.weapon.as_deref(), Some("P90"));
        assert_eq!(fight.weapon_id.as_deref(), Some("p90-weapon-id"));
    }

    #[test]
    fn fight_weapon_selection_ignores_duplicate_damage_candidates() {
        let mut analysis = test_analysis();
        analysis.kill_events.clear();
        analysis.damage_events[2].weapon = Some("G8A1".to_string());

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let fight = report.rounds[0].fights.first().unwrap();

        assert_eq!(fight.weapon.as_deref(), Some("MP5"));
    }

    #[test]
    fn resolves_a_missing_kill_weapon_from_its_exact_replay_event() {
        let mut analysis = test_analysis();
        let kill = analysis.kill_events[0].clone();
        analysis.kill_events[0].weapon = None;
        analysis.events = vec![ReplayEvent {
            round_id: Some(kill.round_id.clone()),
            timestamp: kill.timestamp,
            round_clock: kill.round_clock.clone(),
            event_type: Some("kill".to_string()),
            player_id: kill.killer_id.clone(),
            target_id: Some(kill.victim_id.clone()),
            detail: None,
            weapon: Some("m-p5".to_string()),
            weapon_id: Some("1366019628".to_string()),
            headshot: None,
            confidence: Some("observed".to_string()),
            source_file: "round-01/events.csv".to_string(),
            source_row: 2,
        }];

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        assert_eq!(round.kills[0].weapon.as_deref(), Some("MP5"));
        assert_eq!(round.kills[0].weapon_id.as_deref(), Some("weapon-a"));
        assert_eq!(
            round.replay_events[0].weapon_id.as_deref(),
            Some("1366019628"),
            "events.csv IDs stay raw and are not used as game asset IDs"
        );
    }

    #[test]
    fn includes_recorded_gadget_actions_effects_heals_blasts_and_reinforcements() {
        let mut analysis = test_analysis();
        analysis.actions = vec![
            ReplayAction {
                round_id: Some("round-01".to_string()),
                timestamp: Some(20.0),
                player_id: Some("local".to_string()),
                action: Some("deploy".to_string()),
                phase: Some("placing".to_string()),
                item_id: Some("unrelated-export-id".to_string()),
                item: Some("Reinforcement".to_string()),
                ability_ammo: None,
                ability_charge: Some("true".to_string()),
                tablet: None,
                source_file: "round-01/actions.csv".to_string(),
                source_row: 2,
            },
            ReplayAction {
                round_id: Some("round-01".to_string()),
                timestamp: Some(20.5),
                player_id: Some("local".to_string()),
                action: Some("throw".to_string()),
                phase: Some("release".to_string()),
                item_id: Some("101".to_string()),
                item: Some("Stun Grenade".to_string()),
                ability_ammo: None,
                ability_charge: None,
                tablet: None,
                source_file: "round-01/actions.csv".to_string(),
                source_row: 3,
            },
            ReplayAction {
                round_id: Some("round-01".to_string()),
                timestamp: Some(22.5),
                player_id: Some("enemy".to_string()),
                action: Some("9".to_string()),
                phase: Some("8".to_string()),
                item_id: Some("517".to_string()),
                item: Some("Adrenal Surge".to_string()),
                ability_ammo: None,
                ability_charge: None,
                tablet: None,
                source_file: "round-01/actions.csv".to_string(),
                source_row: 4,
            },
        ];
        analysis.actions.push(ReplayAction {
            round_id: Some("round-01".to_string()),
            timestamp: Some(20.5),
            player_id: Some("local".to_string()),
            action: Some("throw".to_string()),
            phase: Some("release".to_string()),
            item_id: Some("101".to_string()),
            item: Some("Stun Grenade".to_string()),
            ability_ammo: None,
            ability_charge: None,
            tablet: None,
            source_file: "round-01/actions.csv".to_string(),
            source_row: 5,
        });
        analysis.blasts = vec![ReplayBlast {
            round_id: Some("round-01".to_string()),
            timestamp: Some(21.0),
            effect: Some("E123".to_string()),
            gadget: Some("Cluster Charge".to_string()),
            destroys: Some("soft".to_string()),
            player_id: Some("enemy".to_string()),
            player_by: Some("operator".to_string()),
            x: Some(1.0),
            y: Some(2.0),
            z: Some(3.0),
            surface: Some("wall".to_string()),
            hits: Some("H45".to_string()),
            source_file: "round-01/blasts.csv".to_string(),
            source_row: 3,
        }];
        analysis.other_datasets.insert(
            "round-01/timer.csv".to_string(),
            vec![raw_record(
                "round-01/timer.csv",
                2,
                &[("t", "19.0"), ("seconds", "140")],
            )],
        );
        analysis.other_datasets.insert(
            "round-01/player_effects.csv".to_string(),
            vec![
                raw_record(
                    "round-01/player_effects.csv",
                    4,
                    &[
                        ("t", "22.0"),
                        ("clock", "2:18"),
                        ("player", "enemy"),
                        ("effect", "blinded"),
                        ("duration", "4.23"),
                        ("source", "Stun Grenade"),
                        ("object", "O312"),
                        ("by", "local"),
                    ],
                ),
                raw_record(
                    "round-01/player_effects.csv",
                    5,
                    &[
                        ("t", "22.0"),
                        ("clock", "2:18"),
                        ("player", "local"),
                        ("effect", "blinded"),
                        ("duration", "4.23"),
                        ("source", "Stun Grenade"),
                        ("object", "O312"),
                        ("by", "local"),
                    ],
                ),
            ],
        );
        analysis.other_datasets.insert(
            "round-01/heals.csv".to_string(),
            vec![raw_record(
                "round-01/heals.csv",
                5,
                &[
                    ("t", "23.0"),
                    ("clock", "2:17"),
                    ("player", "local"),
                    ("source", "finka"),
                    ("by", "enemy"),
                    ("health_from", "100"),
                    ("health_to", "120"),
                    ("revive", "false"),
                ],
            )],
        );
        analysis.other_datasets.insert(
            "round-01/reinforcements.csv".to_string(),
            vec![raw_record(
                "round-01/reinforcements.csv",
                6,
                &[
                    ("t", "24.0"),
                    ("clock", "2:16"),
                    ("player", "local"),
                    ("on", "wall"),
                    ("result", "done"),
                    ("object", "O123"),
                ],
            )],
        );

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        let find = |event_type: &str| {
            round
                .gadgets
                .iter()
                .find(|gadget| gadget.event_type.as_deref() == Some(event_type))
                .unwrap()
        };

        let action = round
            .gadgets
            .iter()
            .find(|gadget| {
                gadget.event_type.as_deref() == Some("action")
                    && gadget.name.as_deref() == Some("Stun Grenade")
            })
            .unwrap();
        assert_eq!(action.team.as_deref(), Some("ally"));
        assert_eq!(action.owner.as_deref(), Some("local"));
        assert_eq!(action.clock.as_deref(), Some("2:20"));
        assert_eq!(
            round
                .gadgets
                .iter()
                .filter(|gadget| {
                    gadget.event_type.as_deref() == Some("action")
                        && gadget.name.as_deref() == Some("Stun Grenade")
                })
                .count(),
            1
        );
        // Player-facing gadget details must not expose raw export/debug metadata.
        assert!(action.detail.is_none());

        let blast = find("blast");
        assert_eq!(blast.name.as_deref(), Some("Cluster Charge"));
        assert_eq!(blast.team.as_deref(), Some("enemy"));
        assert_eq!(blast.owner.as_deref(), Some("enemy"));
        assert!(blast.detail.is_none());

        let adrenal = round
            .gadgets
            .iter()
            .find(|gadget| gadget.name.as_deref() == Some("Adrenal Surge"))
            .unwrap();
        assert_eq!(adrenal.owner.as_deref(), Some("enemy"));
        assert!(adrenal.detail.is_none());
        assert!(!round.gadgets.iter().any(|gadget| {
            gadget.name.as_deref() == Some("Reinforcement")
                && gadget.event_type.as_deref() == Some("action")
        }));

        let reinforcement = find("reinforcement");
        assert_eq!(reinforcement.team.as_deref(), Some("ally"));
        assert_eq!(reinforcement.activity.as_deref(), Some("done"));
        assert!(reinforcement.detail.is_none());
        assert!(round
            .timeline
            .iter()
            .any(|event| event.kind == "gadget" && event.clock.as_deref() == Some("2:20")));
        assert!(round
            .gadgets
            .iter()
            .all(|gadget| gadget.damage.is_none() && gadget.lethal.is_none()));
    }

    #[test]
    fn coalesces_unphased_ability_echoes_but_keeps_independent_activations() {
        let mut analysis = test_analysis();
        let action = |timestamp, phase: Option<&str>, source_row| ReplayAction {
            round_id: Some("round-01".to_string()),
            timestamp: Some(timestamp),
            player_id: Some("local".to_string()),
            action: Some("ability".to_string()),
            phase: phase.map(str::to_string),
            item_id: Some("578".to_string()),
            item: Some("Soliton Radar Mk III".to_string()),
            ability_ammo: None,
            ability_charge: None,
            tablet: None,
            source_file: "round-01/actions.csv".to_string(),
            source_row,
        };
        analysis.actions = vec![
            action(20.0, Some("5"), 2),
            action(20.56, None, 3),
            action(30.0, None, 4),
        ];

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        let radar_actions: Vec<_> = round
            .gadgets
            .iter()
            .filter(|gadget| {
                gadget.event_type.as_deref() == Some("action")
                    && gadget.name.as_deref() == Some("Soliton Radar Mk III")
            })
            .collect();
        assert_eq!(radar_actions.len(), 2);
        assert_eq!(radar_actions[0].timestamp, Some(20.0));
        assert_eq!(radar_actions[1].timestamp, Some(30.0));
    }

    #[test]
    fn suppresses_consecutive_unphased_ability_echoes_without_phased_companion() {
        // Some gadgets (e.g. E-HEAL Monitor) emit two consecutive unphased ability rows
        // per activation with no numeric-phase companion. Only the first should appear.
        // A second activation more than 5 seconds later must still produce its own entry.
        let mut analysis = test_analysis();
        let action = |timestamp, item_id: &str, item: &str, source_row| ReplayAction {
            round_id: Some("round-01".to_string()),
            timestamp: Some(timestamp),
            player_id: Some("local".to_string()),
            action: Some("ability".to_string()),
            phase: None,
            item_id: Some(item_id.to_string()),
            item: Some(item.to_string()),
            ability_ammo: None,
            ability_charge: None,
            tablet: None,
            source_file: "round-01/actions.csv".to_string(),
            source_row,
        };
        // Activation 1 of E-HEAL: two unphased rows ~1s apart (echo suppressed)
        // Activation 2 of E-HEAL: a single row 50s later (kept as new activation)
        analysis.actions = vec![
            action(41.385, "573", "E-HEAL Monitor", 10),
            action(42.347, "573", "E-HEAL Monitor", 11), // echo within 5s window
            action(90.917, "573", "E-HEAL Monitor", 12), // new activation after >5s
        ];

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        let heal_actions: Vec<_> = round
            .gadgets
            .iter()
            .filter(|gadget| {
                gadget.event_type.as_deref() == Some("action")
                    && gadget.name.as_deref() == Some("E-HEAL Monitor")
            })
            .collect();
        assert_eq!(
            heal_actions.len(),
            2,
            "echo suppressed, two distinct activations kept"
        );
        assert_eq!(heal_actions[0].timestamp, Some(41.385));
        assert_eq!(heal_actions[1].timestamp, Some(90.917));
    }

    #[test]
    fn suppresses_numeric_phase_ability_echoes_within_activation_window() {
        // Some gadgets (e.g. Soliton Radar) emit two numeric-phase ability rows per
        // activation: an initial row and a confirmation ~1 second later. Only the first
        // should appear as a gadget entry. A second activation 10+ seconds later must
        // still produce its own entry.
        let mut analysis = test_analysis();
        let action = |timestamp, phase: Option<&str>, source_row| ReplayAction {
            round_id: Some("round-01".to_string()),
            timestamp: Some(timestamp),
            player_id: Some("local".to_string()),
            action: Some("ability".to_string()),
            phase: phase.map(str::to_string),
            item_id: Some("578".to_string()),
            item: Some("Soliton Radar Mk III".to_string()),
            ability_ammo: None,
            ability_charge: None,
            tablet: None,
            source_file: "round-01/actions.csv".to_string(),
            source_row,
        };
        // Activation 1: two phase=5 rows 1 second apart (echo suppressed)
        // Activation 2: a single phase=5 row 10 seconds later (kept)
        analysis.actions = vec![
            action(84.137, Some("5"), 10),
            action(85.142, Some("5"), 11), // duplicate echo within 5s window
            action(94.5, Some("5"), 12),   // new independent activation after >5s
        ];

        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let round = report
            .rounds
            .iter()
            .find(|round| round.id == "round-01")
            .unwrap();
        let radar_actions: Vec<_> = round
            .gadgets
            .iter()
            .filter(|gadget| {
                gadget.event_type.as_deref() == Some("action")
                    && gadget.name.as_deref() == Some("Soliton Radar Mk III")
            })
            .collect();
        assert_eq!(
            radar_actions.len(),
            2,
            "echo suppressed, two distinct activations kept"
        );
        assert_eq!(radar_actions[0].timestamp, Some(84.137));
        assert_eq!(radar_actions[1].timestamp, Some(94.5));
    }

    #[test]
    fn keeps_round_ids_and_unknowns_without_counting_blasts_as_damage() {
        let mut analysis = test_analysis();
        let report = adapt_match_analysis(&analysis, "round-02").unwrap();

        assert_eq!(
            report
                .rounds
                .iter()
                .map(|round| round.id.as_str())
                .collect::<Vec<_>>(),
            vec!["round-01", "round-02"]
        );
        let local = report.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        assert_eq!(local.dealt, Some(4.25));
        assert_eq!(local.operator.as_deref(), Some("SLEDGE"));
        assert!(report.rounds[1].fights[0].outgoing_damage[0].timestamp == Some(60.0));

        let blast_damage = analysis.blasts.len();
        assert_eq!(blast_damage, 1);
        assert_eq!(
            report.rounds[0]
                .gadgets
                .iter()
                .find(|gadget| gadget.event_type.as_deref() == Some("blast"))
                .unwrap()
                .damage,
            None
        );
        assert_eq!(
            report.rounds[0].blasts[0].gadget.as_deref(),
            Some("Nitro Cell")
        );

        let mut unknown = analysis.damage_events[0].clone();
        unknown.event_id = "unknown-fields".to_string();
        unknown.weapon = None;
        unknown.damage = None;
        unknown.lethal = None;
        unknown.round_clock = None;
        unknown.hit_region = None;
        unknown.damage_score_contribution = 0.0;
        analysis.damage_events.push(unknown);
        analysis.players.insert(
            "unobserved".to_string(),
            test_player("unobserved", "2", "UNKNOWN"),
        );
        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let local = report.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        let unknown_breakdown = local
            .outgoing_damage
            .iter()
            .find(|item| item.event_id.as_deref() == Some("unknown-fields"))
            .unwrap();
        assert_eq!(unknown_breakdown.amount, None);
        assert_eq!(unknown_breakdown.source, None);
        assert_eq!(unknown_breakdown.lethal, None);
        assert_eq!(unknown_breakdown.round_clock, None);
        assert_eq!(unknown_breakdown.hit_region, None);
        assert_eq!(unknown_breakdown.damage_score_contribution, None);
        assert_eq!(local.dealt, None);
        let unobserved = report
            .teams
            .iter()
            .flat_map(|team| &team.players)
            .find(|player| player.id == "unobserved")
            .unwrap();
        assert_eq!(unobserved.dealt, None);
        assert_eq!(unobserved.taken, None);
    }

    #[test]
    fn rejects_a_round_not_in_the_analysis() {
        assert!(adapt_match_analysis(&test_analysis(), "round-99").is_err());
    }

    #[test]
    fn leaves_kill_totals_unknown_when_the_round_has_no_kill_data() {
        let mut analysis = test_analysis();
        analysis.kill_events.clear();
        let report = adapt_match_analysis(&analysis, "round-01").unwrap();
        let local = report.teams[0]
            .players
            .iter()
            .find(|player| player.id == "local")
            .unwrap();
        assert_eq!(local.kills, None);
        assert_eq!(local.deaths, None);
        assert_eq!(report.rounds[0].fights[0].won, None);
    }








}
