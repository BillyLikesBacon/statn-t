use r6_processor::analysis::{
    analyze_export, classify_inferred_headshot, validate_health_transitions,
};
use r6_processor::discovery::discover_export_files;
use r6_processor::models::{AttributionConfidence, CanonicalDamageEvent, HealthRecord};
use r6_processor::parser::csv_parser::parse_csv_file;
use std::path::Path;

#[test]
fn test_headshot_classification_rules() {
    // Lethal bullet head hit -> inferred headshot
    assert!(classify_inferred_headshot(
        Some("head"),
        Some(true),
        Some("bullet")
    ));
    // Nonlethal head hit -> NOT inferred headshot
    assert!(!classify_inferred_headshot(
        Some("head"),
        Some(false),
        Some("bullet")
    ));
    // Lethal non-bullet head event -> NOT inferred headshot
    assert!(!classify_inferred_headshot(
        Some("head"),
        Some(true),
        Some("explosion")
    ));
    // Lethal torso hit -> NOT inferred headshot
    assert!(!classify_inferred_headshot(
        Some("upper_torso"),
        Some(true),
        Some("bullet")
    ));
    // Unknown hit region -> NOT inferred headshot
    assert!(!classify_inferred_headshot(
        None,
        Some(true),
        Some("bullet")
    ));
}

#[test]
fn test_health_transitions_validation() {
    let health = vec![
        HealthRecord {
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(10.0),
            player_id: "P1".into(),
            health: Some(110.0),
            max_health: Some(110.0),
            state: Some("alive".into()),
            cause: None,
            by: None,
            source_file: "health.csv".into(),
            source_row: 2,
        },
        HealthRecord {
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(11.0),
            player_id: "P1".into(),
            health: Some(75.0),
            max_health: Some(110.0),
            state: Some("alive".into()),
            cause: None,
            by: None,
            source_file: "health.csv".into(),
            source_row: 3,
        },
        HealthRecord {
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(12.0),
            player_id: "P1".into(),
            health: Some(49.0),
            max_health: Some(110.0),
            state: Some("alive".into()),
            cause: None,
            by: None,
            source_file: "health.csv".into(),
            source_row: 4,
        },
        HealthRecord {
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(13.0),
            player_id: "P1".into(),
            health: Some(0.0),
            max_health: Some(110.0),
            state: Some("dead".into()),
            cause: None,
            by: None,
            source_file: "health.csv".into(),
            source_row: 5,
        },
    ];

    let matching_damage = vec![
        CanonicalDamageEvent {
            event_id: "e1".into(),
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(11.0),
            round_clock: None,
            attacker_id: Some("P2".into()),
            attacker_name: None,
            victim_id: "P1".into(),
            victim_name: None,
            weapon: None,
            damage: Some(35.0),
            damage_score_contribution: 35.0,
            health_after_hit: Some(75.0),
            lethal: Some(false),
            hit_zone: None,
            hit_region: None,
            hit_side: None,
            damage_class: None,
            cause: None,
            x: None,
            y: None,
            z: None,
            inferred_headshot: false,
            attribution_confidence: AttributionConfidence::Observed,
            attribution_method: "exported_wound_record".into(),
            health_validation: "matched".into(),
            deduplication_status: "unique".into(),
            source_file: "wounds.csv".into(),
            source_row: 2,
        },
        CanonicalDamageEvent {
            event_id: "e2".into(),
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(12.0),
            round_clock: None,
            attacker_id: Some("P2".into()),
            attacker_name: None,
            victim_id: "P1".into(),
            victim_name: None,
            weapon: None,
            damage: Some(26.0),
            damage_score_contribution: 26.0,
            health_after_hit: Some(49.0),
            lethal: Some(false),
            hit_zone: None,
            hit_region: None,
            hit_side: None,
            damage_class: None,
            cause: None,
            x: None,
            y: None,
            z: None,
            inferred_headshot: false,
            attribution_confidence: AttributionConfidence::Observed,
            attribution_method: "exported_wound_record".into(),
            health_validation: "matched".into(),
            deduplication_status: "unique".into(),
            source_file: "wounds.csv".into(),
            source_row: 3,
        },
        CanonicalDamageEvent {
            event_id: "e3".into(),
            match_id: "M1".into(),
            round_id: "round-01".into(),
            timestamp: Some(13.0),
            round_clock: None,
            attacker_id: Some("P2".into()),
            attacker_name: None,
            victim_id: "P1".into(),
            victim_name: None,
            weapon: None,
            damage: Some(49.0),
            damage_score_contribution: 49.0,
            health_after_hit: Some(0.0),
            lethal: Some(true),
            hit_zone: None,
            hit_region: None,
            hit_side: None,
            damage_class: None,
            cause: None,
            x: None,
            y: None,
            z: None,
            inferred_headshot: false,
            attribution_confidence: AttributionConfidence::Observed,
            attribution_method: "exported_wound_record".into(),
            health_validation: "matched".into(),
            deduplication_status: "unique".into(),
            source_file: "wounds.csv".into(),
            source_row: 4,
        },
    ];

    let discrepancies = validate_health_transitions(&health, &matching_damage);
    assert!(discrepancies.is_empty());
}

#[test]
fn test_csv_parser_flexible_columns() {
    let dir = std::env::temp_dir();
    let file_path = dir.join("r6_test_flexible.csv");
    std::fs::write(&file_path, "a,b,c\n1,\"hello, world\",\n2,3,4,extra_val\n").unwrap();

    let out = parse_csv_file(&file_path).unwrap();
    assert_eq!(out.records.len(), 2);
    assert_eq!(out.records[0].get("b"), Some("hello, world"));
    assert_eq!(out.records[0].get("c"), None);
    assert_eq!(out.records[1].get("__extra_col_3"), Some("extra_val"));
    let _ = std::fs::remove_file(&file_path);
}

#[test]
fn test_real_y11s4_export_integration() {
    let export_dir = Path::new("output");
    if !export_dir.exists() {
        return;
    }
    let discovered = discover_export_files(export_dir);
    assert!(!discovered.csv_files.is_empty());
    assert!(!discovered.rounds.is_empty());

    let analysis = analyze_export(&discovered, Vec::new(), Vec::new());
    assert_eq!(analysis.players.len(), 4);
    assert_eq!(analysis.rounds.len(), 1);
    assert!(analysis.damage_events.len() >= 5);
    assert_eq!(analysis.kill_events.len(), 2);
    assert_eq!(analysis.season.as_deref(), Some("Y11S4"));
}

#[test]
fn test_analysis_retains_export_metadata_events_and_raw_datasets() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "r6_analysis_metadata_{}_{}",
        std::process::id(),
        unique
    ));
    let round_dir = root.join("round-01");
    std::fs::create_dir_all(&round_dir).unwrap();

    std::fs::write(
        round_dir.join("identity.json"),
        r#"{
          "match_id": "fixture-match",
          "recorded_by": {"player": "local-player"},
          "team_names": ["Blue", "Orange"],
          "players": [
            {"player": "local-player", "name": "Local"},
            {"player": "enemy-player", "name": "Enemy"}
          ]
        }"#,
    )
    .unwrap();
    std::fs::write(
        round_dir.join("round.json"),
        r#"{
          "mode": "Bomb",
          "round": 1,
          "map": "Fixture Map",
          "game_version": "fixture-version",
          "season": "Y11S4",
          "phases": [
            {"name": "prep", "t": 0.0, "duration": 45.25},
            {"name": "action", "t": 45.25, "duration": 180.5},
            {"name": "end", "t": 225.75, "duration": 3.0}
          ]
        }"#,
    )
    .unwrap();
    std::fs::write(
        root.join("rounds.csv"),
        "round,mode,action_seconds,planted,plant_t,plant_clock\n1,Bomb,180.5,true,130.125,1:55\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("players.csv"),
        concat!(
            "player,team,side,operator,portrait_id,primary_weapon_id,primary_weapon,",
            "secondary_weapon_id,secondary_weapon,primary_gadget_id,primary_gadget,",
            "secondary_gadget_id,secondary_gadget,gadget_weapon_id,gadget_weapon\n",
            "local-player,team-0,attack,Doc,portrait-01,weapon-01,MP5,weapon-02,P9,",
            "gadget-01,Impact Grenade,gadget-02,Barbed Wire,gadget-weapon-01,Nitro Cell\n",
            "enemy-player,team-1,defense,Ash,portrait-02,weapon-03,R4-C,,,,,,,,\n"
        ),
    )
    .unwrap();
    std::fs::write(
        round_dir.join("wounds.csv"),
        concat!(
            "t,clock,player,by,weapon,damage,health,lethal,zone,region,side,damage_class,hit_words,cause,x,y,z\n",
            "12.345678901,2:47,enemy-player,local-player,MP5,12.345678901,87.654321099,,torso,upper_torso,front,bullet,chest,bullet,1.25,2.5,3.75\n",
            "12.345678901,2:47,enemy-player,local-player,MP5,12.345678901,87.654321099,,torso,upper_torso,front,bullet,chest,bullet,1.25,2.5,3.75\n"
        ),
    )
    .unwrap();
    std::fs::write(
        round_dir.join("kills.csv"),
        concat!(
            "t,clock,player,player_operator,target,target_operator,weapon,headshot,confidence,",
            "distance,player_x,player_y,player_z,target_x,target_y,target_z,player_room,target_room,",
            "credited_to,weapon_slot,zone,region,side,damage_class,hit_words,killer_rappel,",
            "victim_rappel,traded,delay\n",
            "14.5,2:45,local-player,Doc,enemy-player,Ash,MP5,false,observed,12.5,1,2,3,4,5,6,",
            "Hallway,Office,local-player,primary,torso,upper_torso,front,bullet,chest,false,false,false,0.2\n"
        ),
    )
    .unwrap();
    std::fs::write(
        round_dir.join("events.csv"),
        "t,clock,type,player,target,detail,weapon,weapon_id,headshot,confidence\n15.25,2:44,kill,local-player,enemy-player,headshot,MP5,weapon-01,true,observed\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("actions.csv"),
        "t,player,action,phase,item_id,item,ability_ammo,ability_charge,tablet\n20.5,local-player,throw,action,gadget-01,Impact Grenade,1,0.5,\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("blasts.csv"),
        "t,effect,gadget,destroys,player,player_by,x,y,z,surface,hits\n21.5,detonate,Nitro Cell,,enemy-player,local-player,1.5,2.5,3.5,concrete,\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("shots.csv"),
        "t,player,weapon,range,weapon_id\n11.5,local-player,MP5,14.25,weapon-01\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("impacts.csv"),
        "t,x,y,z,target,type_code,kind,normal_x,normal_y,normal_z,surface\n12.0,1,2,3,enemy-player,1,bullet,0,1,0,concrete\n",
    )
    .unwrap();
    std::fs::write(
        round_dir.join("health.csv"),
        "t,player,health,max_health,state,cause,by\n12.5,enemy-player,87.654321099,100,alive,bullet,local-player\n",
    )
    .unwrap();

    let discovered = discover_export_files(&root);
    let analysis = analyze_export(&discovered, Vec::new(), Vec::new());

    assert_eq!(analysis.recorded_by_player.as_deref(), Some("local-player"));
    assert_eq!(
        analysis.team_names.as_ref().unwrap(),
        &vec!["Blue".to_string(), "Orange".to_string()]
    );
    assert_eq!(analysis.mode.as_deref(), Some("Bomb"));
    assert_eq!(analysis.game_version.as_deref(), Some("fixture-version"));
    assert_eq!(analysis.season.as_deref(), Some("Y11S4"));

    let local = analysis.players.get("local-player").unwrap();
    assert_eq!(
        local.operators_by_round.get("round-01").map(String::as_str),
        Some("Doc")
    );
    let loadout = local.round_metadata_by_round.get("round-01").unwrap();
    assert_eq!(loadout.portrait_id.as_deref(), Some("portrait-01"));
    assert_eq!(loadout.primary_weapon_id.as_deref(), Some("weapon-01"));
    assert_eq!(loadout.primary_weapon.as_deref(), Some("MP5"));
    assert_eq!(loadout.primary_gadget_id.as_deref(), Some("gadget-01"));
    assert_eq!(loadout.primary_gadget.as_deref(), Some("Impact Grenade"));
    assert_eq!(loadout.gadget_weapon.as_deref(), Some("Nitro Cell"));

    let round = analysis.rounds.first().unwrap();
    assert_eq!(round.round_id, "round-01");
    assert_eq!(round.round_number, Some(1));
    assert_eq!(round.mode.as_deref(), Some("Bomb"));
    assert_eq!(round.preparation_phase_duration, Some(45.25));
    assert_eq!(round.action_phase_duration, Some(180.5));
    assert_eq!(round.end_phase_duration, Some(3.0));
    assert_eq!(round.plant_timestamp, Some(130.125));
    assert_eq!(round.plant_clock.as_deref(), Some("1:55"));

    assert_eq!(analysis.damage_events.len(), 2);
    assert_eq!(analysis.damage_events[0].damage, Some(12.345678901));
    assert_eq!(analysis.damage_events[0].timestamp, Some(12.345678901));
    assert_eq!(
        analysis.damage_events[0].round_clock.as_deref(),
        Some("2:47")
    );
    assert_eq!(analysis.damage_events[0].weapon.as_deref(), Some("MP5"));
    assert_eq!(analysis.damage_events[0].lethal, None);
    assert_eq!(
        analysis.damage_events[0].attribution_confidence,
        AttributionConfidence::Observed
    );
    assert_eq!(
        analysis.damage_events[0].attribution_method,
        "exported_wound_record"
    );
    assert_eq!(
        analysis.damage_events[0].hit_region.as_deref(),
        Some("upper_torso")
    );
    assert_eq!(analysis.damage_events[0].hit_side.as_deref(), Some("front"));
    assert_eq!(
        analysis.damage_events[0].damage_class.as_deref(),
        Some("bullet")
    );
    assert_eq!(analysis.damage_events[0].cause.as_deref(), Some("bullet"));
    assert_eq!(analysis.damage_events[0].deduplication_status, "unique");
    assert_eq!(
        analysis.damage_events[0].damage_score_contribution,
        12.345678901
    );
    assert_eq!(
        analysis.damage_events[1].deduplication_status,
        "duplicate_candidate"
    );
    assert_eq!(analysis.damage_events[1].damage_score_contribution, 0.0);
    assert!(analysis.damage_events[0]
        .source_file
        .ends_with("wounds.csv"));
    assert_eq!(analysis.damage_events[0].source_row, 2);

    let kill = analysis.kill_events.first().unwrap();
    assert_eq!(kill.weapon.as_deref(), Some("MP5"));
    assert_eq!(kill.damage, None);
    assert_eq!(kill.weapon_slot.as_deref(), Some("primary"));
    assert_eq!(kill.exporter_confidence.as_deref(), Some("observed"));
    assert_eq!(kill.killer_operator.as_deref(), Some("Doc"));
    assert_eq!(kill.victim_operator.as_deref(), Some("Ash"));
    assert_eq!(kill.hit_side.as_deref(), Some("front"));
    assert_eq!(kill.killer_room.as_deref(), Some("Hallway"));
    assert_eq!(kill.victim_room.as_deref(), Some("Office"));
    assert_eq!(kill.lethal, None);
    assert_eq!(kill.source_row, 2);

    assert_eq!(analysis.events.len(), 1);
    assert_eq!(analysis.events[0].event_type.as_deref(), Some("kill"));
    assert_eq!(analysis.events[0].weapon_id.as_deref(), Some("weapon-01"));
    assert_eq!(analysis.actions.len(), 1);
    assert_eq!(analysis.actions[0].item.as_deref(), Some("Impact Grenade"));
    assert_eq!(analysis.blasts.len(), 1);
    assert_eq!(analysis.blasts[0].gadget.as_deref(), Some("Nitro Cell"));
    assert_eq!(analysis.blasts[0].hits, None);
    assert!(analysis.blasts[0].source_file.ends_with("blasts.csv"));
    assert_eq!(analysis.health_records.len(), 1);

    for dataset in [
        "players.csv",
        "wounds.csv",
        "kills.csv",
        "rounds.csv",
        "events.csv",
        "actions.csv",
        "blasts.csv",
        "shots.csv",
        "impacts.csv",
        "health.csv",
    ] {
        assert!(analysis
            .other_datasets
            .values()
            .flatten()
            .any(|record| { record.source_file.ends_with(dataset) }));
    }
    assert_eq!(analysis.raw_json.len(), 2);

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn test_overlay_loader_real_processed_match() {
    use r6_processor::overlay::loader::load_processed_match;
    let match_dir = Path::new("processed_output/Match-d352d3bc-b28d-4e88-807f-85a181c882ad");
    if !match_dir.exists() {
        return;
    }
    let m = load_processed_match(match_dir).unwrap();
    assert_eq!(m.rounds.len(), 1);
    let r1 = m.round_data.get("round-01").unwrap();
    assert_eq!(r1.team_a.len() + r1.team_b.len(), 4);
    assert!(r1.team_a_total + r1.team_b_total > 0.0);
}

#[test]
fn test_watcher_rec_filter_and_db_idempotency() {
    use r6_processor::database::{is_replay_processed, record_replay_status};
    use r6_processor::watcher::is_rec_file;

    assert!(is_rec_file(Path::new("Match-01-R01.rec")));
    assert!(is_rec_file(Path::new("Match-01-R01.REC")));
    assert!(!is_rec_file(Path::new("Match-01-R01.tmp")));

    let db_path = std::env::temp_dir().join("r6_test_idempotency.db");
    let _ = std::fs::remove_file(&db_path);

    let canon = "C:/Replays/Match-01-R01.rec";
    // Failed attempt must remain retryable
    record_replay_status(&db_path, canon, 1024, "abc123", "failed", Some("transient")).unwrap();
    assert!(!is_replay_processed(&db_path, canon, 1024, "abc123").unwrap());

    // Successful attempt must not be processed again
    record_replay_status(&db_path, canon, 1024, "abc123", "success", None).unwrap();
    assert!(is_replay_processed(&db_path, canon, 1024, "abc123").unwrap());

    let _ = std::fs::remove_file(&db_path);
}
