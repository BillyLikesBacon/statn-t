use crate::analysis::MatchAnalysis;
use crate::models::{CanonicalDamageEvent, CanonicalKillEvent, HealthRecord, PlayerStats};
use crate::visualization::generate_bodymap;
use chrono::Utc;
use csv::Writer;
use serde_json::json;
use std::path::{Path, PathBuf};

pub fn export_match(
    analysis: &MatchAnalysis,
    output_root: &Path,
    source_replay: &str,
    source_executable: &str,
    generate_images: bool,
) -> anyhow::Result<PathBuf> {
    let match_dir_name = if analysis.match_id.starts_with("Match-") {
        analysis.match_id.clone()
    } else {
        format!("Match-{}", analysis.match_id)
    };
    let match_dir = output_root.join(&match_dir_name);
    std::fs::create_dir_all(&match_dir)?;

    let mut generated_files: Vec<String> = Vec::new();

    // 1. Match-level summaries
    let match_summary_path = match_dir.join("match-summary.csv");
    {
        let mut wtr = Writer::from_path(&match_summary_path)?;
        wtr.write_record([
            "MatchID",
            "Map",
            "GameVersion",
            "Season",
            "Players",
            "Rounds",
            "DamageEvents",
            "Kills",
        ])?;
        wtr.write_record([
            &analysis.match_id,
            analysis.map.as_deref().unwrap_or(""),
            analysis.game_version.as_deref().unwrap_or(""),
            analysis.season.as_deref().unwrap_or(""),
            &analysis.players.len().to_string(),
            &analysis.rounds.len().to_string(),
            &analysis.damage_events.len().to_string(),
            &analysis.kill_events.len().to_string(),
        ])?;
        wtr.flush()?;
    }
    generated_files.push(match_summary_path.display().to_string());

    let rounds_summary_path = match_dir.join("rounds-summary.csv");
    {
        let mut wtr = Writer::from_path(&rounds_summary_path)?;
        wtr.write_record([
            "MatchID",
            "RoundID",
            "Map",
            "GameVersion",
            "Season",
            "DamageEvents",
            "Kills",
            "PlayersCount",
        ])?;
        for r in &analysis.rounds {
            wtr.write_record([
                &r.match_id,
                &r.round_id,
                r.map.as_deref().unwrap_or(""),
                r.game_version.as_deref().unwrap_or(""),
                r.season.as_deref().unwrap_or(""),
                &r.damage_events.to_string(),
                &r.kills.to_string(),
                &r.players_count.to_string(),
            ])?;
        }
        wtr.flush()?;
    }
    generated_files.push(rounds_summary_path.display().to_string());

    let all_stats_path = match_dir.join("all-player-stats.csv");
    write_player_stats_csv(&all_stats_path, &analysis.player_stats)?;
    generated_files.push(all_stats_path.display().to_string());

    let dmg_events_path = match_dir.join("damage-events.csv");
    let all_dmg_refs: Vec<&CanonicalDamageEvent> = analysis.damage_events.iter().collect();
    write_damage_csv(&dmg_events_path, &all_dmg_refs)?;
    generated_files.push(dmg_events_path.display().to_string());

    let kills_path = match_dir.join("kills.csv");
    let all_kill_refs: Vec<&CanonicalKillEvent> = analysis.kill_events.iter().collect();
    write_kills_csv(&kills_path, &all_kill_refs)?;
    generated_files.push(kills_path.display().to_string());

    let deaths_path = match_dir.join("deaths.csv");
    write_kills_csv(&deaths_path, &all_kill_refs)?;
    generated_files.push(deaths_path.display().to_string());

    let assists_path = match_dir.join("assists.csv");
    {
        let mut wtr = Writer::from_path(&assists_path)?;
        wtr.write_record([
            "Match",
            "Round",
            "Timestamp",
            "AssisterID",
            "VictimID",
            "Note",
        ])?;
        wtr.flush()?;
    }
    generated_files.push(assists_path.display().to_string());

    // 2. Per-player directories
    let players_dir = match_dir.join("players");
    std::fs::create_dir_all(&players_dir)?;

    for (pid, p_info) in &analysis.players {
        let p_dir = players_dir.join(pid);
        std::fs::create_dir_all(&p_dir)?;

        // player-info.json
        let info_path = p_dir.join("player-info.json");
        let info_json = json!({
            "match_id": p_info.match_id,
            "player_id": p_info.player_id,
            "display_name": p_info.display_name,
            "profile_id": p_info.profile_id,
            "account_id": p_info.account_id,
            "team": p_info.team,
            "side": p_info.side,
            "operators_used": p_info.operators_by_round,
            "rounds_played": p_info.rounds_played,
            "source_files": p_info.source_files,
            "data_quality_warnings": analysis.validation.season_warnings,
        });
        std::fs::write(&info_path, serde_json::to_string_pretty(&info_json)?)?;
        generated_files.push(info_path.display().to_string());

        // player-stats.csv
        let p_stats: Vec<PlayerStats> = analysis
            .player_stats
            .iter()
            .filter(|s| s.player_id == *pid)
            .cloned()
            .collect();
        let p_stats_path = p_dir.join("player-stats.csv");
        write_player_stats_csv(&p_stats_path, &p_stats)?;
        generated_files.push(p_stats_path.display().to_string());

        // damage-dealt.csv
        let dealt: Vec<&CanonicalDamageEvent> = analysis
            .damage_events
            .iter()
            .filter(|d| d.attacker_id.as_deref() == Some(pid.as_str()))
            .collect();
        let dealt_path = p_dir.join("damage-dealt.csv");
        write_damage_csv(&dealt_path, &dealt)?;
        generated_files.push(dealt_path.display().to_string());

        // damage-received.csv
        let received: Vec<&CanonicalDamageEvent> = analysis
            .damage_events
            .iter()
            .filter(|d| d.victim_id == *pid)
            .collect();
        let received_path = p_dir.join("damage-received.csv");
        write_damage_csv(&received_path, &received)?;
        generated_files.push(received_path.display().to_string());

        // wounds.csv (all wounds involving player)
        let wounds: Vec<&CanonicalDamageEvent> = analysis
            .damage_events
            .iter()
            .filter(|d| d.attacker_id.as_deref() == Some(pid.as_str()) || d.victim_id == *pid)
            .collect();
        let wounds_path = p_dir.join("wounds.csv");
        write_damage_csv(&wounds_path, &wounds)?;
        generated_files.push(wounds_path.display().to_string());

        // kills.csv & deaths.csv
        let p_kills: Vec<&CanonicalKillEvent> = analysis
            .kill_events
            .iter()
            .filter(|k| k.killer_id.as_deref() == Some(pid.as_str()))
            .collect();
        let p_kills_path = p_dir.join("kills.csv");
        write_kills_csv(&p_kills_path, &p_kills)?;
        generated_files.push(p_kills_path.display().to_string());

        let p_deaths: Vec<&CanonicalKillEvent> = analysis
            .kill_events
            .iter()
            .filter(|k| k.victim_id == *pid)
            .collect();
        let p_deaths_path = p_dir.join("deaths.csv");
        write_kills_csv(&p_deaths_path, &p_deaths)?;
        generated_files.push(p_deaths_path.display().to_string());

        let p_assists_path = p_dir.join("assists.csv");
        {
            let mut wtr = Writer::from_path(&p_assists_path)?;
            wtr.write_record([
                "Match",
                "Round",
                "Timestamp",
                "AssisterID",
                "VictimID",
                "Note",
            ])?;
            wtr.flush()?;
        }
        generated_files.push(p_assists_path.display().to_string());

        // health.csv
        let p_health: Vec<&HealthRecord> = analysis
            .health_records
            .iter()
            .filter(|h| h.player_id == *pid)
            .collect();
        let p_health_path = p_dir.join("health.csv");
        write_health_csv(&p_health_path, &p_health)?;
        generated_files.push(p_health_path.display().to_string());

        if generate_images {
            let bm_path = p_dir.join("damage-bodymap.png");
            generate_bodymap(&bm_path, &received)?;
            generated_files.push(bm_path.display().to_string());
        }
    }

    // 3. Round-level directories
    let rounds_dir = match_dir.join("rounds");
    std::fs::create_dir_all(&rounds_dir)?;
    for r in &analysis.rounds {
        let r_dir = rounds_dir.join(&r.round_id);
        std::fs::create_dir_all(&r_dir)?;

        let r_dmg: Vec<&CanonicalDamageEvent> = analysis
            .damage_events
            .iter()
            .filter(|d| d.round_id == r.round_id)
            .collect();
        let r_dmg_path = r_dir.join("damage-events.csv");
        write_damage_csv(&r_dmg_path, &r_dmg)?;
        generated_files.push(r_dmg_path.display().to_string());

        let r_kills: Vec<&CanonicalKillEvent> = analysis
            .kill_events
            .iter()
            .filter(|k| k.round_id == r.round_id)
            .collect();
        let r_kills_path = r_dir.join("kills.csv");
        write_kills_csv(&r_kills_path, &r_kills)?;
        generated_files.push(r_kills_path.display().to_string());

        if generate_images {
            let bm_dir = r_dir.join("player-bodymaps");
            std::fs::create_dir_all(&bm_dir)?;
            for pid in analysis.players.keys() {
                let p_r_dmg: Vec<&CanonicalDamageEvent> = r_dmg
                    .iter()
                    .copied()
                    .filter(|d| d.victim_id == *pid)
                    .collect();
                let bm_path = bm_dir.join(format!("{}.png", pid));
                generate_bodymap(&bm_path, &p_r_dmg)?;
                generated_files.push(bm_path.display().to_string());
            }
        }
    }

    // 4. Validation reports
    let val_json_path = match_dir.join("validation-report.json");
    std::fs::write(
        &val_json_path,
        serde_json::to_string_pretty(&analysis.validation)?,
    )?;
    generated_files.push(val_json_path.display().to_string());

    let val_csv_path = match_dir.join("validation-report.csv");
    {
        let mut wtr = Writer::from_path(&val_csv_path)?;
        wtr.write_record(["Metric", "Value"])?;
        wtr.write_record(["MatchID", &analysis.validation.match_id])?;
        wtr.write_record([
            "DiscoveredRounds",
            &analysis.validation.discovered_rounds.to_string(),
        ])?;
        wtr.write_record([
            "DiscoveredPlayers",
            &analysis.validation.discovered_players.to_string(),
        ])?;
        wtr.write_record(["ParsedFiles", &analysis.validation.parsed_files.to_string()])?;
        wtr.write_record([
            "ParsedRecords",
            &analysis.validation.parsed_records.to_string(),
        ])?;
        wtr.write_record([
            "MalformedRecords",
            &analysis.validation.malformed_records.to_string(),
        ])?;
        wtr.write_record([
            "MissingPlayerIdentities",
            &analysis.validation.missing_player_identities.to_string(),
        ])?;
        wtr.write_record([
            "UnknownHitRegions",
            &analysis.validation.unknown_hit_regions.to_string(),
        ])?;
        wtr.write_record([
            "UnattributedWounds",
            &analysis.validation.unattributed_wounds.to_string(),
        ])?;
        wtr.write_record([
            "InferredHeadshots",
            &analysis.validation.inferred_headshots.to_string(),
        ])?;
        wtr.write_record([
            "DuplicateCandidates",
            &analysis.validation.duplicate_candidates.to_string(),
        ])?;
        wtr.write_record([
            "HealthDiscrepancies",
            &analysis.validation.health_discrepancies.to_string(),
        ])?;
        wtr.flush()?;
    }
    generated_files.push(val_csv_path.display().to_string());

    // 5. Export manifest
    let manifest_path = match_dir.join("export-manifest.json");
    let manifest = json!({
        "application": "R6 Replay Processor",
        "application_version": "1.0.0",
        "source_executable": source_executable,
        "match_id": analysis.match_id,
        "source_replay": source_replay,
        "game_version": analysis.game_version.as_deref().unwrap_or(""),
        "container_version": serde_json::Value::Null,
        "export_timestamp": Utc::now().to_rfc3339(),
        "players_processed": analysis.players.len(),
        "rounds_processed": analysis.rounds.len(),
        "files_processed": analysis.validation.parsed_files,
        "records_processed": analysis.validation.parsed_records,
        "warnings": analysis.validation.exporter_warnings,
        "errors": [],
        "data_quality": {
            "season_warning": !analysis.validation.season_warnings.is_empty(),
            "unknown_hit_regions": analysis.validation.unknown_hit_regions,
            "unattributed_damage_events": analysis.validation.unattributed_wounds,
            "health_discrepancies": analysis.validation.health_discrepancies,
        }
    });
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;
    generated_files.push(manifest_path.display().to_string());

    let files_manifest_path = match_dir.join("generated-files-manifest.csv");
    {
        let mut wtr = Writer::from_path(&files_manifest_path)?;
        wtr.write_record(["FilePath"])?;
        for f in &generated_files {
            wtr.write_record([f])?;
        }
        wtr.flush()?;
    }

    Ok(match_dir)
}

fn write_player_stats_csv(path: &Path, stats: &[PlayerStats]) -> anyhow::Result<()> {
    let mut wtr = Writer::from_path(path)?;
    wtr.write_record([
        "Match",
        "PlayerID",
        "PlayerName",
        "Team",
        "RoundsPlayed",
        "Kills",
        "Deaths",
        "Assists",
        "Headshots",
        "HeadshotPercentage",
        "DamageDealt",
        "DamageReceived",
        "AverageDamagePerRound",
        "AverageKillsPerRound",
        "FirstKills",
        "FirstDeaths",
        "Plants",
        "Defuses",
        "Revives",
        "UnknownEvents",
    ])?;
    for s in stats {
        wtr.write_record([
            &s.match_id,
            &s.player_id,
            &s.player_name,
            s.team.as_deref().unwrap_or(""),
            &s.rounds_played.to_string(),
            &s.kills.to_string(),
            &s.deaths.to_string(),
            &s.assists.map(|v| v.to_string()).unwrap_or_default(),
            &s.headshots.to_string(),
            &s.headshot_percentage
                .map(|v| format!("{:.2}", v))
                .unwrap_or_default(),
            &format!("{:.2}", s.damage_dealt),
            &format!("{:.2}", s.damage_received),
            &s.average_damage_per_round
                .map(|v| format!("{:.2}", v))
                .unwrap_or_default(),
            &s.average_kills_per_round
                .map(|v| format!("{:.2}", v))
                .unwrap_or_default(),
            &s.first_kills.map(|v| v.to_string()).unwrap_or_default(),
            &s.first_deaths.map(|v| v.to_string()).unwrap_or_default(),
            &s.plants.map(|v| v.to_string()).unwrap_or_default(),
            &s.defuses.map(|v| v.to_string()).unwrap_or_default(),
            &s.revives.map(|v| v.to_string()).unwrap_or_default(),
            &s.unknown_events.to_string(),
        ])?;
    }
    wtr.flush()?;
    Ok(())
}

fn write_damage_csv(path: &Path, events: &[&CanonicalDamageEvent]) -> anyhow::Result<()> {
    let mut wtr = Writer::from_path(path)?;
    wtr.write_record([
        "Match",
        "Round",
        "Timestamp",
        "RoundClock",
        "AttackerID",
        "AttackerName",
        "VictimID",
        "VictimName",
        "Weapon",
        "Damage",
        "DamageScoreContribution",
        "HealthAfterHit",
        "Lethal",
        "HitZone",
        "HitRegion",
        "HitSide",
        "DamageClass",
        "Cause",
        "X",
        "Y",
        "Z",
        "AttributionConfidence",
        "AttributionMethod",
        "HealthValidation",
        "DeduplicationStatus",
        "SourceFile",
        "SourceRow",
    ])?;
    for e in events {
        wtr.write_record([
            &e.match_id,
            &e.round_id,
            &e.timestamp.map(|v| v.to_string()).unwrap_or_default(),
            e.round_clock.as_deref().unwrap_or(""),
            e.attacker_id.as_deref().unwrap_or(""),
            e.attacker_name.as_deref().unwrap_or(""),
            &e.victim_id,
            e.victim_name.as_deref().unwrap_or(""),
            e.weapon.as_deref().unwrap_or(""),
            &e.damage.map(|v| v.to_string()).unwrap_or_default(),
            &format!("{:.2}", e.damage_score_contribution),
            &e.health_after_hit
                .map(|v| v.to_string())
                .unwrap_or_default(),
            &e.lethal.map(|v| v.to_string()).unwrap_or_default(),
            e.hit_zone.as_deref().unwrap_or(""),
            e.hit_region.as_deref().unwrap_or(""),
            e.hit_side.as_deref().unwrap_or(""),
            e.damage_class.as_deref().unwrap_or(""),
            e.cause.as_deref().unwrap_or(""),
            &e.x.map(|v| v.to_string()).unwrap_or_default(),
            &e.y.map(|v| v.to_string()).unwrap_or_default(),
            &e.z.map(|v| v.to_string()).unwrap_or_default(),
            e.attribution_confidence.as_str(),
            &e.attribution_method,
            &e.health_validation,
            &e.deduplication_status,
            &e.source_file,
            &e.source_row.to_string(),
        ])?;
    }
    wtr.flush()?;
    Ok(())
}

fn write_kills_csv(path: &Path, kills: &[&CanonicalKillEvent]) -> anyhow::Result<()> {
    let mut wtr = Writer::from_path(path)?;
    wtr.write_record([
        "Match",
        "Round",
        "Timestamp",
        "RoundClock",
        "KillerID",
        "KillerName",
        "VictimID",
        "VictimName",
        "CreditedTo",
        "Weapon",
        "KillType",
        "Headshot",
        "InferredHeadshot",
        "HitRegion",
        "SourceFile",
        "SourceRow",
    ])?;
    for k in kills {
        wtr.write_record([
            &k.match_id,
            &k.round_id,
            &k.timestamp.map(|v| v.to_string()).unwrap_or_default(),
            k.round_clock.as_deref().unwrap_or(""),
            k.killer_id.as_deref().unwrap_or(""),
            k.killer_name.as_deref().unwrap_or(""),
            &k.victim_id,
            k.victim_name.as_deref().unwrap_or(""),
            k.credited_to.as_deref().unwrap_or(""),
            k.weapon.as_deref().unwrap_or(""),
            k.kill_type.as_deref().unwrap_or(""),
            &k.headshot.map(|v| v.to_string()).unwrap_or_default(),
            &k.inferred_headshot.to_string(),
            k.hit_region.as_deref().unwrap_or(""),
            &k.source_file,
            &k.source_row.to_string(),
        ])?;
    }
    wtr.flush()?;
    Ok(())
}

fn write_health_csv(path: &Path, records: &[&HealthRecord]) -> anyhow::Result<()> {
    let mut wtr = Writer::from_path(path)?;
    wtr.write_record([
        "Timestamp",
        "PlayerID",
        "Health",
        "MaxHealth",
        "State",
        "Cause",
        "RelatedPlayer",
        "SourceFile",
    ])?;
    for h in records {
        wtr.write_record([
            &h.timestamp.map(|v| v.to_string()).unwrap_or_default(),
            &h.player_id,
            &h.health.map(|v| v.to_string()).unwrap_or_default(),
            &h.max_health.map(|v| v.to_string()).unwrap_or_default(),
            h.state.as_deref().unwrap_or(""),
            h.cause.as_deref().unwrap_or(""),
            h.by.as_deref().unwrap_or(""),
            &h.source_file,
        ])?;
    }
    wtr.flush()?;
    Ok(())
}
