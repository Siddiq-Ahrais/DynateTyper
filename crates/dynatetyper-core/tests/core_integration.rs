use crossbeam_channel::{unbounded, Receiver};
use dynatetyper_core::{
    config::*,
    conflict::ConflictDetector,
    crypto::*,
    event::CoreEvent::{self, *},
    input::{listener::CaptureStateMachine, runner::Runner, InputCall, MockInput},
    profiles::ProfileService as P,
    *,
};
use std::{
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tempfile::{tempdir, TempDir};

const KEY: [u8; 32] = [42; 32];
const PLAIN: &str = include_str!("fixtures/v1_plain.toml");
const ENCRYPTED: &str = include_str!("fixtures/v1_encrypted.dnt");
const CORRUPT: &str = include_str!("fixtures/corrupt_ciphertext.dnt");
const INVALID: &str = include_str!("fixtures/invalid_toml.toml");
fn store(raw: Option<&str>) -> (TempDir, ConfigStore<MemoryKeyStore>) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("config.toml");
    if let Some(raw) = raw {
        fs::write(&path, raw).unwrap();
    }
    (dir, ConfigStore::new(path, MemoryKeyStore::default()))
}
fn strings(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}
fn keyboard(keys: &[&str]) -> Entry {
    Entry {
        id: "k".into(),
        enabled: true,
        interval_ms: 10,
        duration_ms: 0,
        max_executions: 3,
        action: Action::Keyboard {
            keys: strings(keys),
            steps: Vec::new(),
            timing_mode: KeyboardTimingMode::Fixed,
            hold_mode: KeyHoldMode::Fixed,
            hold_ms: 0,
        },
    }
}
fn mouse(n: u8) -> Entry {
    Entry {
        id: "m".into(),
        action: Action::Mouse {
            button: MouseButton::Right,
            clicks_per_trigger: n,
            position_mode: PositionMode::Fixed,
            x: -100,
            y: 25,
        },
        ..keyboard(&[])
    }
}

#[test]
fn missing_is_read_only() {
    let (_dir, s) = store(None);
    let out = s.load().unwrap();
    assert!(out.created_default && !out.migrated_from_v1);
    assert_eq!(out.config, AppConfig::default());
    assert!(!s.path().exists());
    assert_eq!(s.key_store.get_key(), Err(KeyStoreError::NoEntry));
}
fn migration(raw: &str, encrypted: bool) {
    let (dir, s) = store(Some(raw));
    if encrypted {
        s.key_store.store_key(&KEY).unwrap();
    }
    let out = s.load().unwrap();
    assert!(out.migrated_from_v1 && !out.created_default);
    let c = out.config;
    assert_eq!(c.schema_version, 2);
    assert_eq!(c.encrypt_config, encrypted);
    assert_eq!(P::list_profiles(&c), ["Default", "Work"]);
    assert_eq!(c.active_profile, "Work");
    let old = |id: &str, keys: &[&str], interval_ms, duration_ms| Entry {
        id: id.into(),
        interval_ms,
        duration_ms,
        max_executions: 0,
        ..keyboard(keys)
    };
    assert_eq!(c.profiles[0].entries, [old("a", &["A"], 500, 0)]);
    assert_eq!(
        c.active_profile().unwrap().entries,
        [
            old("b", &["Ctrl", "Shift", "F5"], 100, 2500),
            old("c", &["NumEnter"], 200, 4000)
        ]
    );
    let backup = dir.path().join("config.toml.v1.bak");
    assert_eq!(fs::read(&backup).unwrap(), raw.as_bytes());
    assert_eq!(
        is_encrypted(&fs::read_to_string(s.path()).unwrap()),
        encrypted
    );
    let again = s.load().unwrap();
    assert!(!again.migrated_from_v1);
    assert_eq!(again.config, c);
    fs::write(s.path(), format!("schema_version = 1\n{PLAIN}")).unwrap();
    assert!(s.load().unwrap().migrated_from_v1);
    assert_eq!(fs::read(backup).unwrap(), raw.as_bytes());
}
#[test]
fn migrate_plain() {
    migration(PLAIN, false)
}
#[test]
fn migrate_encrypted() {
    migration(ENCRYPTED, true)
}
#[test]
fn schema_and_mouse_defaults() {
    assert!(matches!(
        parse_config_toml("schema_version='2'"),
        Err(ConfigParseError::InvalidToml(_))
    ));
    let (c, m) = parse_config_toml(
        r#"schema_version=2
active_profile="p"
[[profiles]]
name="p"
[[profiles.entries]]
id="mouse"
interval_ms=20
kind="mouse"
button="middle"
position_mode="current""#,
    )
    .unwrap();
    assert!(!m && c.encrypt_config);
    let e = &c.profiles[0].entries[0];
    assert!(e.enabled);
    assert_eq!((e.max_executions, e.duration_ms), (0, 0));
    assert_eq!(
        e.action,
        Action::Mouse {
            button: MouseButton::Middle,
            clicks_per_trigger: 1,
            position_mode: PositionMode::Current,
            x: 0,
            y: 0
        }
    );
}
#[test]
fn damaged_or_future_config_unchanged() {
    for raw in [CORRUPT, INVALID, "schema_version=3", "DNTCRYPTAA==:AAAA"] {
        let (dir, s) = store(Some(raw));
        s.key_store.store_key(&KEY).unwrap();
        let e = s.load().unwrap_err();
        match raw {
            INVALID => assert!(matches!(e, ConfigLoadError::ParseFailed(_))),
            "schema_version=3" => assert_eq!(e, ConfigLoadError::UnsupportedSchema(3)),
            _ => assert!(matches!(e, ConfigLoadError::DecryptFailed(_))),
        }
        assert_eq!(fs::read(s.path()).unwrap(), raw.as_bytes());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
#[test]
fn keychain_failures_do_not_generate() {
    let (_dir, s) = store(Some(ENCRYPTED));
    assert_eq!(
        s.load().unwrap_err(),
        ConfigLoadError::Keychain(KeyStoreError::NoEntry)
    );
    assert_eq!(s.key_store.get_key(), Err(KeyStoreError::NoEntry));
    for e in [
        KeyStoreError::PlatformFailure("offline".into()),
        KeyStoreError::InvalidKey("size".into()),
    ] {
        s.key_store.set_read_failure(Some(e.clone()));
        assert_eq!(s.load().unwrap_err(), ConfigLoadError::Keychain(e.clone()));
        assert_eq!(ensure_key_exists(&s.key_store), Err(e));
        s.key_store.set_read_failure(None);
        assert_eq!(s.key_store.get_key(), Err(KeyStoreError::NoEntry));
        assert_eq!(fs::read(s.path()).unwrap(), ENCRYPTED.as_bytes());
    }
    ensure_key_exists(&s.key_store).unwrap();
    let key = s.key_store.get_key().unwrap();
    ensure_key_exists(&s.key_store).unwrap();
    assert_eq!(key, s.key_store.get_key().unwrap());
}
#[test]
fn archive_and_reset() {
    let (_dir, s) = store(Some(INVALID));
    let (p, c) = s.archive_corrupt_and_reset().unwrap();
    assert_eq!(c, AppConfig::default());
    assert_eq!(s.load().unwrap().config, c);
    fs::write(s.path(), CORRUPT).unwrap();
    let (q, _) = s.archive_corrupt_and_reset().unwrap();
    assert_ne!(q, p);
    assert_eq!(fs::read_to_string(p).unwrap(), INVALID);
    assert_eq!(fs::read_to_string(q).unwrap(), CORRUPT);
}
#[test]
fn atomic_save_toggle_and_rollback() {
    let (dir, s) = store(None);
    let mut c = AppConfig::default();
    P::add_entry(&mut c, mouse(2)).unwrap();
    s.save(&c).unwrap();
    let encrypted = fs::read_to_string(s.path()).unwrap();
    assert!(is_encrypted(&encrypted));
    let bak = dir.path().join("config.toml.bak");
    fs::create_dir(&bak).unwrap();
    assert!(s.set_encryption(&mut c, false).is_err());
    assert!(c.encrypt_config);
    assert_eq!(s.load().unwrap().config, c);
    assert!(!dir.path().join("config.toml.tmp").exists());
    fs::remove_dir(&bak).unwrap();
    s.set_encryption(&mut c, false).unwrap();
    assert_eq!(fs::read_to_string(&bak).unwrap(), encrypted);
    assert_eq!(s.key_store.get_key(), Err(KeyStoreError::NoEntry));
    assert!(!c.encrypt_config);
    let plain = fs::read_to_string(s.path()).unwrap();
    assert!(!is_encrypted(&plain));
    assert_eq!(s.load().unwrap().config, c);
    s.set_encryption(&mut c, true).unwrap();
    assert_eq!(fs::read_to_string(bak).unwrap(), plain);
    assert!(c.encrypt_config);
    assert_eq!(s.load().unwrap().config, c);
}
#[test]
fn validation() {
    for keys in [
        &[][..],
        &[""],
        &["Alt", "alt"],
        &["A", "B"],
        &["Ctrl", "Shift", "AltGr", "Win", "A"],
    ] {
        assert!(P::validate_entry(&keyboard(keys)).is_err());
    }
    assert!(P::validate_entry_for_hotkey(&keyboard(&["f6"]), Some("F6")).is_err());
    assert!(P::validate_entry_for_hotkey(&keyboard(&["Ctrl", "F6"]), Some("F6")).is_err());
    assert!(P::validate_entry_for_hotkey(&keyboard(&["F6"]), Some("F8")).is_ok());
    assert!(P::validate_entry_for_hotkey(&keyboard(&["F8"]), Some("F8")).is_err());
    let mut e = keyboard(&["Ctrl", "Shift", "Win", "X"]);
    for n in [9, 10, 10000, MAX_INTERVAL_MS, MAX_INTERVAL_MS + 1] {
        e.interval_ms = n;
        assert_eq!(
            P::validate_entry(&e).is_ok(),
            (MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&n)
        );
    }
    e.interval_ms = 10;
    for n in [0, 3600000, 3600001] {
        e.duration_ms = n;
        assert_eq!(P::validate_entry(&e).is_ok(), n <= 3600000);
    }
    for n in 0..=3 {
        assert_eq!(P::validate_entry(&mouse(n)).is_ok(), matches!(n, 1 | 2));
    }
}
#[test]
fn profiles_and_entries() {
    let mut c = AppConfig::default();
    assert!(P::delete_profile(&mut c, "Default").is_err());
    assert!(P::create_profile(&mut c, " ").is_err());
    P::create_profile(&mut c, " Work ").unwrap();
    assert!(P::create_profile(&mut c, "Work").is_err());
    P::switch_profile(&mut c, "Work").unwrap();
    for n in 0..20 {
        P::add_entry(
            &mut c,
            Entry {
                id: n.to_string(),
                ..mouse(1)
            },
        )
        .unwrap();
    }
    assert!(P::add_entry(&mut c, keyboard(&["A"])).is_err());
    P::edit_entry(
        &mut c,
        Entry {
            id: "1".into(),
            ..keyboard(&["B"])
        },
    )
    .unwrap();
    assert!(!P::toggle_entry_enabled(&mut c, "1").unwrap());
    P::delete_entry(&mut c, "0").unwrap();
    assert_eq!(c.active_profile().unwrap().entries.len(), 19);
    P::clear_entries(&mut c).unwrap();
    assert!(c.active_profile().unwrap().entries.is_empty());
    P::delete_profile(&mut c, "Work").unwrap();
    assert_eq!(c.active_profile, "Default");
}
#[test]
fn conflicts() {
    for keys in [
        &["delete", "ALT", "cTrL"][..],
        &["f4", "alt"],
        &["printscreen"],
    ] {
        assert!(ConflictDetector::check_conflict(&strings(keys)).is_some());
    }
    assert_eq!(
        ConflictDetector::check_conflict(&strings(&["Ctrl", "Q"])),
        None
    );
}

#[test]
fn capture_combo_and_cancel() {
    let mut s = CaptureStateMachine::default();
    s.start_capture().unwrap();
    assert_eq!(
        s.press("A"),
        [KeyPressed("A".into()), ComboCaptured(strings(&["A"]))]
    );
    assert!(!s.is_capturing());
    s.start_capture().unwrap();
    s.press("Alt");
    assert_eq!(s.release("Alt"), [KeyReleased("Alt".into())]);
    assert_eq!(s.press("Esc"), [CaptureCancelled]);
    assert!(!s.is_capturing());
    s.start_capture().unwrap();
    for m in ["Ctrl", "Shift", "Win"] {
        assert_eq!(s.press(m), [KeyPressed(m.into())]);
    }
    assert!(s.press("Alt").is_empty());
    assert_eq!(
        s.press("Esc"),
        [
            KeyPressed("Esc".into()),
            ComboCaptured(strings(&["Ctrl", "Shift", "Win", "Esc"]))
        ]
    );
    s.set_running(true);
    assert!(s.start_capture().is_err());
}
#[test]
fn shortcuts_debounce_and_reservation() {
    let mut s = CaptureStateMachine::default();
    assert_eq!(s.toggle_hotkey(), "F6");
    // Toggle emits ShortcutRun when idle and ShortcutStop when running, with key-repeat debounce.
    assert_eq!(s.press("F6"), vec![ShortcutRun]);
    assert!(s.press("F6").is_empty());
    s.release("F6");
    s.set_running(true);
    assert_eq!(s.press("F6"), vec![ShortcutStop]);
    assert!(s.press("F6").is_empty());
    s.release("F6");
    s.set_running(false);

    // Reserved toggle hotkey cannot be captured as an action key.
    s.start_capture().unwrap();
    assert!(matches!(s.press("F6").as_slice(), [Warning(_)]));
    s.cancel_capture();
    assert!(s.press("F6").is_empty());
    s.release("F6");

    // Rebinding hotkey to F8 works, cancels on Esc, rejects modifiers, and unlocks F6 for capture.
    s.start_hotkey_rebind().unwrap();
    assert_eq!(s.press("Esc"), vec![HotkeyRebindCancelled]);
    assert!(!s.is_rebinding_hotkey());

    s.start_hotkey_rebind().unwrap();
    assert!(matches!(s.press("Ctrl").as_slice(), [Warning(_)]));
    assert!(s.is_rebinding_hotkey());
    assert_eq!(s.press("F8"), vec![HotkeyCaptured("F8".into())]);
    assert!(!s.is_rebinding_hotkey());
    assert_eq!(s.toggle_hotkey(), "F8");
    // Held right after capture does not double-fire.
    assert!(s.press("F8").is_empty());
    s.release("F8");
    assert_eq!(s.press("F8"), vec![ShortcutRun]);
    s.release("F8");

    // Old F6 can now be recorded as a regular keyboard action.
    s.start_capture().unwrap();
    assert_eq!(
        s.press("F6"),
        vec![KeyPressed("F6".into()), ComboCaptured(strings(&["F6"]))]
    );
}
fn runner() -> (
    Runner,
    Arc<MockInput>,
    Receiver<CoreEvent>,
    Arc<AtomicUsize>,
) {
    let input = Arc::new(MockInput::default());
    let (tx, rx) = unbounded();
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let r = Runner::new(
        input.clone(),
        tx,
        Some(Arc::new(move || {
            n.fetch_add(1, Ordering::Relaxed);
        })),
    );
    (r, input, rx, calls)
}
fn finish(rx: &Receiver<CoreEvent>) -> Vec<CoreEvent> {
    let mut events = vec![];
    loop {
        let event = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        events.push(event.clone());
        if event == RunFinished {
            return events;
        }
    }
}
#[test]
fn parallel_counts_completion_and_repaint() {
    let (r, input, rx, calls) = runner();
    let mut h = r
        .start(&[
            keyboard(&["Ctrl", "A"]),
            mouse(2),
            Entry {
                enabled: false,
                ..mouse(1)
            },
        ])
        .unwrap();
    let events = finish(&rx);
    assert!(!h.is_running());
    h.join();
    assert_eq!(events.len(), 4);
    assert_eq!(events[0], RunStarted);
    for id in ["k", "m"] {
        assert!(events.contains(&EntryFinished(id.into())));
    }
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    let log = input.calls();
    assert_eq!(log.len(), 6);
    for action in [
        InputCall::KeyCombo(strings(&["Ctrl", "A"])),
        InputCall::MouseClick(MouseButton::Right, Some(Point { x: -100, y: 25 }), 2),
    ] {
        assert_eq!(log.iter().filter(|(_, a)| *a == action).count(), 3);
    }
}
#[test]
fn duration_and_execution_limit_first_wins() {
    for (duration_ms, max_executions) in [(60, 0), (60, 20), (10000, 1)] {
        let (r, input, rx, _) = runner();
        let before = Instant::now();
        let mut h = r
            .start(&[Entry {
                duration_ms,
                max_executions,
                interval_ms: 10000,
                ..mouse(1)
            }])
            .unwrap();
        finish(&rx);
        h.join();
        assert_eq!(input.calls().len(), 1);
        if duration_ms == 60 {
            assert!(before.elapsed() >= Duration::from_millis(60));
        }
        assert!(before.elapsed() < Duration::from_secs(1));
    }
}
#[test]
fn empty_warns() {
    let (r, input, rx, _) = runner();
    let msg = "No active action to run";
    assert_eq!(
        r.start(&[Entry {
            enabled: false,
            ..mouse(1)
        }])
        .err()
        .unwrap(),
        msg
    );
    assert_eq!(rx.try_recv().unwrap(), Warning(msg.into()));
    assert!(input.calls().is_empty());
}
#[test]
fn long_wait_interruptible_and_drop_stops() {
    for by_drop in [false, true] {
        let (r, input, rx, _) = runner();
        let mut h = r
            .start(&[Entry {
                interval_ms: 10000,
                max_executions: 0,
                ..keyboard(&["Ctrl", "B"])
            }])
            .unwrap();
        let start = Instant::now();
        while input.calls().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        assert!(h.is_running());
        let now = Instant::now();
        if by_drop {
            drop(h)
        } else {
            h.stop();
            assert!(!h.is_running());
        }
        let elapsed = now.elapsed();
        assert!(elapsed < Duration::from_millis(100), "{elapsed:?}");
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [RunStarted, EntryFinished("k".into()), RunStopped]
        );
    }
}

#[test]
fn failed_read_preserves_existing_key() {
    let (_dir, s) = store(Some(ENCRYPTED));
    s.key_store.store_key(&KEY).unwrap();
    s.key_store
        .set_read_failure(Some(KeyStoreError::PlatformFailure("offline".into())));
    assert!(s.save(&AppConfig::default()).is_err());
    assert!(s.archive_corrupt_and_reset().is_err());
    s.key_store.set_read_failure(None);
    assert_eq!(s.key_store.get_key().unwrap(), KEY);
    assert_eq!(fs::read_to_string(s.path()).unwrap(), ENCRYPTED);
}

#[test]
fn failed_combo_releases_and_finishes() {
    let (r, input, rx, _) = runner();
    input.fail_next_combo(input::InputError::SimulationFailed("failure".into()));
    let keys = strings(&["Ctrl", "Shift", "A"]);
    let mut h = r.start(&[keyboard(&["Ctrl", "Shift", "A"])]).unwrap();
    let events = finish(&rx);
    h.join();
    assert!(!h.is_running());
    assert!(matches!(events[1], Warning(_)));
    let log = input.calls();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].1, InputCall::KeyCombo(keys.clone()));
    assert_eq!(log[1].1, InputCall::ReleaseKeys(keys));
}

#[test]
fn current_position_ignores_stored_coordinates() {
    let (r, input, rx, _) = runner();
    let mut e = mouse(1);
    e.max_executions = 1;
    if let Action::Mouse { position_mode, .. } = &mut e.action {
        *position_mode = PositionMode::Current;
    }
    let mut h = r.start(&[e]).unwrap();
    finish(&rx);
    h.join();
    assert_eq!(
        input.calls()[0].1,
        InputCall::MouseClick(MouseButton::Right, None, 1)
    );
}

#[test]
fn route_formatting_fixed_and_recorded() {
    let steps = vec![
        KeyStep {
            keys: strings(&["A"]),
            delay_after_ms: 900,
            hold_ms: 45,
        },
        KeyStep {
            keys: strings(&["A"]),
            delay_after_ms: 1500,
            hold_ms: 50,
        },
        KeyStep {
            keys: strings(&["C"]),
            delay_after_ms: 0,
            hold_ms: 60,
        },
    ];
    assert_eq!(format_route(&steps, KeyboardTimingMode::Fixed), "A-A-C");
    assert_eq!(
        format_route(&steps, KeyboardTimingMode::Recorded),
        "A900-A1500-C"
    );

    let full: Vec<KeyStep> = ["A", "A", "B", "B", "D", "D", "C", "C"]
        .into_iter()
        .map(|k| KeyStep::new(vec![k.to_string()]))
        .collect();
    assert_eq!(
        format_route(&full, KeyboardTimingMode::Fixed),
        "A-A-B-B-D-D-C-C"
    );

    let numeric = vec![
        KeyStep {
            keys: strings(&["1"]),
            delay_after_ms: 900,
            hold_ms: 0,
        },
        KeyStep {
            keys: strings(&["F2"]),
            delay_after_ms: 1500,
            hold_ms: 0,
        },
        KeyStep::new(strings(&["Ctrl", "A"])),
    ];
    assert_eq!(
        format_route(&numeric, KeyboardTimingMode::Recorded),
        "1(900)-F2(1500)-Ctrl+A"
    );
}

#[test]
fn sequence_capture_timing_hold_repeat_suppression_and_modifiers() {
    let mut s = CaptureStateMachine::default();
    s.start_sequence_capture().unwrap();
    assert!(s.is_sequence_capturing());
    let t0 = Instant::now();

    // Press A at t=0, OS key-repeat at t=300ms (ignored), release at t=400ms (hold=400ms).
    assert_eq!(
        s.press_at("A", t0),
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 0,
                keys: strings(&["A"]),
                prev_delay_ms: None,
            }
        ]
    );
    assert!(s.press_at("A", t0 + Duration::from_millis(300)).is_empty());
    assert_eq!(
        s.release_at("A", t0 + Duration::from_millis(400)),
        vec![
            KeyReleased("A".into()),
            StepHoldUpdated {
                step_index: 0,
                hold_ms: 400,
            }
        ]
    );

    // Press A again at t=900ms (gap=900ms), release at t=950ms (hold=50ms).
    assert_eq!(
        s.press_at("A", t0 + Duration::from_millis(900)),
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 1,
                keys: strings(&["A"]),
                prev_delay_ms: Some(900),
            }
        ]
    );
    assert_eq!(
        s.release_at("A", t0 + Duration::from_millis(950)),
        vec![
            KeyReleased("A".into()),
            StepHoldUpdated {
                step_index: 1,
                hold_ms: 50,
            }
        ]
    );

    // Press C at t=2400ms (gap=1500ms).
    assert_eq!(
        s.press_at("C", t0 + Duration::from_millis(2400)),
        vec![
            KeyPressed("C".into()),
            StepRecorded {
                step_index: 2,
                keys: strings(&["C"]),
                prev_delay_ms: Some(1500),
            }
        ]
    );
    s.release_at("C", t0 + Duration::from_millis(2460));

    // Standalone Shift tap at t=2700ms..2820ms (gap=300ms, hold=120ms).
    assert_eq!(
        s.press_at("Shift", t0 + Duration::from_millis(2700)),
        vec![KeyPressed("Shift".into())]
    );
    assert_eq!(
        s.release_at("Shift", t0 + Duration::from_millis(2820)),
        vec![
            KeyReleased("Shift".into()),
            StepRecorded {
                step_index: 3,
                keys: strings(&["Shift"]),
                prev_delay_ms: Some(300),
            },
            StepHoldUpdated {
                step_index: 3,
                hold_ms: 120,
            }
        ]
    );

    // Toggle hotkey F6 stays blocked and keeps capturing.
    assert!(matches!(
        s.press_at("F6", t0 + Duration::from_millis(2900))
            .as_slice(),
        [Warning(_)]
    ));
    s.release_at("F6", t0 + Duration::from_millis(2920));
    assert!(s.is_sequence_capturing());

    // Esc cancels recording.
    assert_eq!(
        s.press_at("Esc", t0 + Duration::from_millis(3000)),
        vec![CaptureCancelled]
    );
    assert!(!s.is_capturing());
}

#[test]
fn sequence_playback_loops_from_first_key_and_supports_hold() {
    let (r, input, rx, _) = runner();
    let entry = Entry {
        id: "seq".into(),
        enabled: true,
        interval_ms: 10,
        duration_ms: 0,
        max_executions: 2,
        action: Action::Keyboard {
            keys: Vec::new(),
            steps: vec![
                KeyStep {
                    keys: strings(&["A"]),
                    delay_after_ms: 15,
                    hold_ms: 10,
                },
                KeyStep {
                    keys: strings(&["B"]),
                    delay_after_ms: 15,
                    hold_ms: 10,
                },
                KeyStep {
                    keys: strings(&["C"]),
                    delay_after_ms: 0,
                    hold_ms: 10,
                },
            ],
            timing_mode: KeyboardTimingMode::Recorded,
            hold_mode: KeyHoldMode::Recorded,
            hold_ms: 0,
        },
    };
    let mut h = r.start(&[entry]).unwrap();
    finish(&rx);
    h.join();

    let calls: Vec<InputCall> = input.calls().into_iter().map(|(_, c)| c).collect();
    assert_eq!(
        calls,
        vec![
            InputCall::PressKeys(strings(&["A"])),
            InputCall::ReleaseKeys(strings(&["A"])),
            InputCall::PressKeys(strings(&["B"])),
            InputCall::ReleaseKeys(strings(&["B"])),
            InputCall::PressKeys(strings(&["C"])),
            InputCall::ReleaseKeys(strings(&["C"])),
            InputCall::PressKeys(strings(&["A"])),
            InputCall::ReleaseKeys(strings(&["A"])),
            InputCall::PressKeys(strings(&["B"])),
            InputCall::ReleaseKeys(strings(&["B"])),
            InputCall::PressKeys(strings(&["C"])),
            InputCall::ReleaseKeys(strings(&["C"])),
        ]
    );
}

#[test]
fn sequence_mid_hold_stop_releases_keys_immediately() {
    let (r, input, rx, _) = runner();
    let entry = Entry {
        id: "hold".into(),
        enabled: true,
        interval_ms: 10,
        duration_ms: 0,
        max_executions: 0,
        action: Action::Keyboard {
            keys: Vec::new(),
            steps: vec![KeyStep::new(strings(&["W"]))],
            timing_mode: KeyboardTimingMode::Fixed,
            hold_mode: KeyHoldMode::Fixed,
            hold_ms: 10_000,
        },
    };
    let mut h = r.start(&[entry]).unwrap();
    let wait_start = Instant::now();
    while input.calls().is_empty() {
        assert!(wait_start.elapsed() < Duration::from_secs(2));
        std::thread::yield_now();
    }
    let stop_start = Instant::now();
    h.stop();
    assert!(stop_start.elapsed() < Duration::from_millis(150));
    assert_eq!(
        rx.try_iter().collect::<Vec<_>>(),
        [RunStarted, EntryFinished("hold".into()), RunStopped]
    );
    let calls: Vec<InputCall> = input.calls().into_iter().map(|(_, c)| c).collect();
    assert_eq!(
        calls,
        vec![
            InputCall::PressKeys(strings(&["W"])),
            InputCall::ReleaseKeys(strings(&["W"])),
        ]
    );
}

#[test]
fn sequence_config_v2_round_trip_and_legacy_compat() {
    let (_dir, s) = store(None);
    let mut cfg = AppConfig::default();
    let seq = Entry {
        id: "seq1".into(),
        enabled: true,
        interval_ms: 250,
        duration_ms: 0,
        max_executions: 3,
        action: Action::Keyboard {
            keys: Vec::new(),
            steps: vec![
                KeyStep {
                    keys: strings(&["A"]),
                    delay_after_ms: 900,
                    hold_ms: 40,
                },
                KeyStep {
                    keys: strings(&["C"]),
                    delay_after_ms: 0,
                    hold_ms: 55,
                },
            ],
            timing_mode: KeyboardTimingMode::Recorded,
            hold_mode: KeyHoldMode::Recorded,
            hold_ms: 80,
        },
    };
    P::add_entry(&mut cfg, seq.clone()).unwrap();
    s.save(&cfg).unwrap();
    let loaded = s.load().unwrap().config;
    assert_eq!(loaded.active_profile().unwrap().entries[0], seq);

    // Legacy v2 entry with only `keys` still parses cleanly.
    let (legacy_v2, migrated) = parse_config_toml(
        r#"schema_version = 2
active_profile = "Default"
[[profiles]]
name = "Default"
[[profiles.entries]]
id = "old"
interval_ms = 100
kind = "keyboard"
keys = ["Ctrl", "A"]"#,
    )
    .unwrap();
    assert!(!migrated);
    let entry = &legacy_v2.profiles[0].entries[0];
    assert_eq!(
        entry.action.keyboard_steps(),
        vec![KeyStep::new(strings(&["Ctrl", "A"]))]
    );
}

#[test]
fn ll_and_window_fallback_deduplication_and_injected_capture() {
    let mut s = CaptureStateMachine::default();
    let t0 = Instant::now();

    // Injected hotkeys must never trigger automation while idle or running.
    assert!(s.handle_ll_event("F6", true, true, t0).is_empty());
    assert!(s.handle_ll_event("F6", false, true, t0).is_empty());
    s.set_running(true);
    assert!(s.handle_ll_event("F6", true, true, t0).is_empty());
    s.set_running(false);

    // When WH_KEYBOARD_LL delivers keys, matching window WM_KEYDOWN/WM_KEYUP must deduplicate.
    s.start_sequence_capture().unwrap();
    let ll_down = s.handle_ll_event("A", true, false, t0);
    assert_eq!(
        ll_down,
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 0,
                keys: strings(&["A"]),
                prev_delay_ms: None,
            }
        ]
    );
    let (win_dup_down, used_fb) = s.handle_window_event("A", true, t0 + Duration::from_millis(2));
    assert!(win_dup_down.is_empty());
    assert!(!used_fb);

    let ll_up = s.handle_ll_event("A", false, false, t0 + Duration::from_millis(40));
    assert_eq!(
        ll_up,
        vec![
            KeyReleased("A".into()),
            StepHoldUpdated {
                step_index: 0,
                hold_ms: 40,
            }
        ]
    );
    let (win_dup_up, used_fb) = s.handle_window_event("A", false, t0 + Duration::from_millis(42));
    assert!(win_dup_up.is_empty());
    assert!(!used_fb);

    // Fast double-tap A-A still records the 2nd press once and deduplicates its window message.
    let ll_down2 = s.handle_ll_event("A", true, false, t0 + Duration::from_millis(60));
    assert_eq!(
        ll_down2,
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 1,
                keys: strings(&["A"]),
                prev_delay_ms: Some(60),
            }
        ]
    );
    let (win_dup_down2, used_fb) = s.handle_window_event("A", true, t0 + Duration::from_millis(62));
    assert!(win_dup_down2.is_empty());
    assert!(!used_fb);

    // Injected keys during interactive capture (virtual keyboard / key remapper) are accepted.
    let ll_inj = s.handle_ll_event("C", true, true, t0 + Duration::from_millis(160));
    assert_eq!(
        ll_inj,
        vec![
            KeyPressed("C".into()),
            StepRecorded {
                step_index: 2,
                keys: strings(&["C"]),
                prev_delay_ms: Some(100),
            }
        ]
    );
    assert_eq!(s.capture_event_counts(), (4, 0));

    // When WH_KEYBOARD_LL misses events completely, focused-window fallback records cleanly.
    s.start_sequence_capture().unwrap();
    let (fb_a1, used_fb) = s.handle_window_event("A", true, t0);
    assert!(used_fb);
    assert_eq!(
        fb_a1,
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 0,
                keys: strings(&["A"]),
                prev_delay_ms: None,
            }
        ]
    );
    let (fb_a1_up, used_fb) = s.handle_window_event("A", false, t0 + Duration::from_millis(50));
    assert!(used_fb);
    assert_eq!(
        fb_a1_up,
        vec![
            KeyReleased("A".into()),
            StepHoldUpdated {
                step_index: 0,
                hold_ms: 50,
            }
        ]
    );
    let (fb_a2, used_fb) = s.handle_window_event("A", true, t0 + Duration::from_millis(900));
    assert!(used_fb);
    assert_eq!(
        fb_a2,
        vec![
            KeyPressed("A".into()),
            StepRecorded {
                step_index: 1,
                keys: strings(&["A"]),
                prev_delay_ms: Some(900),
            }
        ]
    );
    s.handle_window_event("A", false, t0 + Duration::from_millis(940));
    let (fb_c, used_fb) = s.handle_window_event("C", true, t0 + Duration::from_millis(2400));
    assert!(used_fb);
    assert_eq!(
        fb_c,
        vec![
            KeyPressed("C".into()),
            StepRecorded {
                step_index: 2,
                keys: strings(&["C"]),
                prev_delay_ms: Some(1500),
            }
        ]
    );
    s.handle_window_event("C", false, t0 + Duration::from_millis(2450));
    assert_eq!(s.capture_event_counts(), (0, 6));
}

#[cfg(windows)]
#[test]
fn windows_listener_and_window_bridge_end_to_end() {
    use dynatetyper_core::input::listener::GlobalKeyboardListener;

    let (tx, rx) = unbounded();
    let mut listener = GlobalKeyboardListener::start(tx, None).unwrap();
    let bridge = listener.window_bridge();
    assert!(!bridge.is_interactive());

    listener.start_sequence_capture().unwrap();
    assert!(bridge.is_interactive());
    // Simulate WM_KEYDOWN/WM_KEYUP for 'A' (0x41) via fallback bridge when LL hook didn't fire.
    assert!(bridge.handle_window_key(0x41, 0x1e, false, true));
    assert!(bridge.handle_window_key(0x41, 0x1e, false, false));

    let received: Vec<CoreEvent> = rx.try_iter().collect();
    assert!(received.iter().any(|e| matches!(
        e,
        StepRecorded {
            step_index: 0,
            keys,
            prev_delay_ms: None
        } if keys == &strings(&["A"])
    )));
    assert!(received
        .iter()
        .any(|e| matches!(e, StepHoldUpdated { step_index: 0, .. })));
    assert_eq!(listener.capture_event_counts(), (0, 2));

    listener.cancel_capture();
    assert!(!bridge.is_interactive());
    listener.stop().unwrap();
}
