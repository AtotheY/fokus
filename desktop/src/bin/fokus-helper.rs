use chrono::Local;
use fokus::*;
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Write},
    os::fd::AsRawFd,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

fn sync_hosts(path: &Path, sites: &[String], system: bool) -> Result<(), String> {
    let old = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let new = hosts_content(&old, sites)?;
    if old != new {
        if fs::read_to_string(path).map_err(|e| e.to_string())? != old {
            return Err("Another app is updating the hosts file. Retrying…".into());
        }
        write_atomic(path, new.as_bytes()).map_err(|e| e.to_string())?;
        if system {
            let _ = Command::new("/usr/bin/dscacheutil")
                .arg("-flushcache")
                .status();
            let _ = Command::new("/usr/bin/killall")
                .args(["-HUP", "mDNSResponder"])
                .status();
        }
    }
    Ok(())
}

fn clear_nonblocking(stream: &UnixStream) -> Result<(), String> {
    let fd = stream.as_raw_fd();
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 && (flags & libc::O_NONBLOCK) != 0 {
            let _ = libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK);
        }
    }
    stream.set_nonblocking(false).map_err(|e| e.to_string())
}

fn read_request(stream: &mut UnixStream) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(8192usize.saturating_sub(data.len()));
                data.extend_from_slice(&buf[..take]);
                if data.len() >= 8192 || serde_json::from_slice::<Value>(&data).is_ok() {
                    break;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                ) =>
            {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("Timed out waiting for request.".into());
                }
                let mut pfd = libc::pollfd {
                    fd: stream.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                unsafe {
                    libc::poll(&mut pfd, 1, remaining.as_millis().min(2000) as i32);
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(data)
}

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().collect();
    let sandbox = args.get(1).is_some_and(|s| s == "--sandbox");
    let (base, hosts, socket) = if sandbox {
        if unsafe { libc::geteuid() } == 0 {
            return Err("Use a normal account for sandbox runs.".into());
        }
        let dir = PathBuf::from(args.get(2).ok_or("Missing sandbox directory")?);
        (dir.clone(), dir.join("hosts"), dir.join("control.sock"))
    } else {
        (
            PathBuf::from(SERVICE),
            PathBuf::from("/private/etc/hosts"),
            PathBuf::from(SOCKET),
        )
    };
    if args.get(1).is_some_and(|s| s == "--clear") {
        return sync_hosts(&hosts, &[], true);
    }
    let state_file = base.join("rules.json");
    let stats_file = base.join("stats.json");
    let pending_edits_file = base.join("pending_edits.json");
    let daily_balances_file = base.join("daily_balances.json");
    let mut rules = load_rules(&state_file)?;
    let mut stats = stats::StatsStore::load(&stats_file);
    let mut daily_balances = daily_limits::DailyBalanceStore::load(&daily_balances_file);
    if daily_balances.rollover(&mut rules, Local::now()) {
        let _ = write_atomic(&state_file, &serde_json::to_vec(&rules).unwrap());
        let _ = daily_balances.save(&daily_balances_file);
    }
    let startup_pruned = stats.prune(&Local::now());
    if stats_file.exists() && startup_pruned {
        if let Err(err) = stats.save(&stats_file) {
            eprintln!("Could not save pruned statistics: {err}");
        }
    } else if !stats_file.exists() {
        // Defer creating stats.json until data or explicit preferences are written.
    } else if let Err(err) = stats.save(&stats_file) {
        eprintln!("Could not save statistics at startup: {err}");
    }
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).map_err(|e| e.to_string())?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    if !sandbox {
        let uid: u32 = args
            .get(1)
            .ok_or("Missing owner")?
            .parse()
            .map_err(|_| "Invalid owner")?;
        std::os::unix::fs::chown(&socket, Some(uid), None).map_err(|e| e.to_string())?;
    }
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let boot = Instant::now();
    let mut last = boot - Duration::from_secs(60);
    let mut applied: Option<Vec<String>> = None;
    let mut problem = None;
    let mut gate = gate::Gate::default();
    gate.pending_edits = pending_edits::PendingStore::load(&pending_edits_file);
    let mut usage_protected = false;
    let mut usage_dirty = false;
    let mut usage_saved = boot;
    let mut pending_export: Option<(u64, String, stats::PreparedExport)> = None;
    loop {
        let mut request = None;
        let mut prompt = None;
        if let Ok((mut stream, _)) = listener.accept() {
            let response = (|| -> Result<(), String> {
                clear_nonblocking(&stream)?;
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .map_err(|e| e.to_string())?;
                stream
                    .set_write_timeout(Some(Duration::from_secs(2)))
                    .map_err(|e| e.to_string())?;
                let data = read_request(&mut stream)?;
                let req: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
                if req == json!({"type":"strictStatus"}) {
                    let now_dt = Local::now();
                    prompt = Some(json!({
                        "strictUntil": rules.strict_until(now_dt),
                        "strictActive": rules.strict_active(now_dt),
                        "strictContinuous": rules.strict_continuous(now_dt),
                    }));
                    return Ok(());
                }
                if req["type"] == "previewLock" {
                    let sequence: Vec<Step> = serde_json::from_value(req["sequence"].clone())
                        .map_err(|_| "Choose a valid unlock sequence.".to_string())?;
                    let difficulty = req["difficulty"]
                        .as_u64()
                        .and_then(|v| u8::try_from(v).ok())
                        .ok_or("Choose a math starting level between 1 and 10.")?;
                    let blanks = req["blanks"]
                        .as_u64()
                        .and_then(|v| u8::try_from(v).ok())
                        .ok_or("Choose a valid Sudoku difficulty tier.")?;
                    let preview = policy::preview_sequence(&sequence, difficulty, blanks)?;
                    prompt = Some(json!({"preview": preview}));
                    return Ok(());
                }
                if req["type"] == "previewProfile" {
                    let profile: policy::BlockerProfile = serde_json::from_value(req["profile"].clone())
                        .map_err(|e| format!("Invalid blocker profile: {e}"))?;
                    let preview = policy::preview_profile(&profile)?;
                    prompt = Some(json!({"preview": preview}));
                    return Ok(());
                }
                if req["type"] == "appUsageSummary" {
                    let days = req["days"].as_i64().unwrap_or(7);
                    prompt = Some(json!({
                        "usage": app_usage::view(&stats.app_usage, Local::now().date_naive(), days)
                    }));
                    return Ok(());
                }
                if req["type"] == "appUsageSample" {
                    if stats.can_record(stats::Metric::AppUsage)
                        && req["privacyRevision"].as_u64() == Some(stats.privacy_revision)
                    {
                        let group_apps = rules.groups.iter().flat_map(|group| &group.apps);
                        let limits = rules.daily_limits.iter().filter(|limit| limit.enabled)
                            .filter_map(|limit| limit.target.strip_prefix("app:"));
                        let mut configured = group_apps.map(|app| app.id.as_str()).chain(limits).peekable();
                        let eligible = configured.peek().is_some() && req["eligible"] == true;
                        let target = req["bundleId"].as_str().filter(|bundle| {
                            configured.any(|configured| configured.eq_ignore_ascii_case(bundle))
                        }).and_then(|bundle| validate_target_key(&format!("app:{bundle}")).ok());
                        usage_dirty |= stats.usage_sampler.record(
                            &mut stats.app_usage,
                            Local::now(),
                            boot.elapsed().as_millis() as u64,
                            eligible,
                            usage_protected,
                            target.map(|target| target.to_ascii_lowercase()),
                        );
                    }
                    prompt = Some(json!({ "ok": true }));
                    return Ok(());
                }
                if req["type"] == "dailyUsageSample" {
                    let targets: Vec<String> = req["targets"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(String::from)
                                .collect()
                        })
                        .unwrap_or_default();
                    let eligible = req["eligible"].as_bool().unwrap_or(false);
                    let browser_access = req["browserAccess"].as_bool().unwrap_or(true);
                    let mono_ms = boot.elapsed().as_millis() as u64;
                    let now_dt = Local::now();
                    let exhausted = daily_balances.record_sample(
                        &targets,
                        eligible,
                        mono_ms,
                        &mut rules,
                        now_dt,
                    );
                    if let Err(err) = daily_balances.save(&daily_balances_file) {
                        eprintln!("Could not save daily balances: {err}");
                    }
                    if !exhausted.is_empty() {
                        let _ = write_atomic(&state_file, &serde_json::to_vec(&rules).unwrap());
                    }
                    prompt = Some(json!({
                        "exhausted": exhausted,
                        "dailyLimitsView": daily_balances.view(&rules, now_dt, browser_access),
                    }));
                    return Ok(());
                }
                if req["type"] == "statsPrefs" {
                    let patch: stats::StatsPreferencesPatch = serde_json::from_value(req)
                        .map_err(|_| "Invalid statistics preference payload.".to_string())?;
                    let mut next_stats = stats.clone();
                    next_stats.apply_preferences_patch(&patch);
                    next_stats
                        .save(&stats_file)
                        .map_err(|err| format!("Could not save statistics preferences: {err}"))?;
                    stats = next_stats;
                    pending_export = None;
                    return Ok(());
                }
                if req["type"] == "deleteStats" {
                    let mut next_stats = stats.clone();
                    next_stats.delete_all();
                    next_stats
                        .save(&stats_file)
                        .map_err(|err| format!("Could not save cleared statistics: {err}"))?;
                    stats = next_stats;
                    pending_export = None;
                    return Ok(());
                }
                if req["type"] == "deleteSelectedStats" {
                    let del_req: stats::DeleteSelectedRequest = serde_json::from_value(req)
                        .map_err(|_| "Invalid selective deletion request.".to_string())?;
                    let mut next_stats = stats.clone();
                    next_stats.delete_selected(&del_req)?;
                    next_stats
                        .save(&stats_file)
                        .map_err(|err| format!("Could not save updated statistics: {err}"))?;
                    stats = next_stats;
                    pending_export = None;
                    return Ok(());
                }
                if req["type"] == "previewExport" {
                    let exp_req: stats::ExportRequest = serde_json::from_value(req)
                        .map_err(|_| "Invalid export preview request.".to_string())?;
                    let now_dt = Local::now();
                    let (prepared, pruned) = stats.prepare_export_at(&exp_req, &now_dt)?;
                    if pruned {
                        if let Err(err) = stats.save(&stats_file) {
                            eprintln!("Could not save pruned statistics: {err}");
                        }
                    }
                    let snapshot_id = format!("{:016x}", fastrand::u64(..));
                    pending_export = Some((stats.privacy_revision, snapshot_id.clone(), prepared.clone()));
                    prompt = Some(json!({
                        "preview": prepared,
                        "snapshotId": snapshot_id,
                    }));
                    return Ok(());
                }
                if req["type"] == "exportStats" {
                    let now_dt = Local::now();
                    if stats.prune(&now_dt) {
                        stats.privacy_revision = stats.privacy_revision.saturating_add(1);
                        pending_export = None;
                        if let Err(err) = stats.save(&stats_file) {
                            eprintln!("Could not save pruned statistics: {err}");
                        }
                    }
                    if let Some(snapshot_id) = req["snapshotId"].as_str() {
                        let Some((rev, expected_id, prepared)) = pending_export.as_ref() else {
                            return Err("Preview is out of date. Generate a new preview before saving.".into());
                        };
                        if expected_id != snapshot_id || *rev != stats.privacy_revision {
                            pending_export = None;
                            return Err("Preview is out of date. Generate a new preview before saving.".into());
                        }
                        if prepared.is_empty {
                            return Err("Nothing selected to save. Select at least one metric with saved data.".into());
                        }
                        let format_str = match prepared.format {
                            stats::ExportFormat::Csv => "csv",
                            stats::ExportFormat::Json => "json",
                        };
                        prompt = Some(json!({
                            "format": format_str,
                            "defaultFilename": prepared.default_filename,
                            "content": prepared.content,
                        }));
                        return Ok(());
                    }
                    let format = req["format"].as_str().unwrap_or("json");
                    let tz = req["timeZone"].as_str().unwrap_or("Local");
                    let data = match format {
                        "csv" => json!({
                            "format": "csv",
                            "defaultFilename": format!("nomore-statistics-{}.csv", stats::local_date_key(&now_dt)),
                            "content": stats.export_csv_at(tz, &now_dt),
                        }),
                        _ => json!({
                            "format": "json",
                            "defaultFilename": format!("nomore-statistics-{}.json", stats::local_date_key(&now_dt)),
                            "content": serde_json::to_string_pretty(&stats.export_json_at(tz, &now_dt)).unwrap_or_default(),
                        }),
                    };
                    prompt = Some(data);
                    return Ok(());
                }
                if req["type"] == "submitFeedback" {
                    let context = req["context"].as_str().unwrap_or("");
                    let reason = req["reason"].as_str().unwrap_or("");
                    let mut next_stats = stats.clone();
                    next_stats.record_feedback(context, reason, &Local::now())?;
                    next_stats
                        .save(&stats_file)
                        .map_err(|err| format!("Could not save feedback: {err}"))?;
                    stats = next_stats;
                    return Ok(());
                }
                if req["type"] == "foreground" {
                    let signal: liveness::ForegroundSignal = serde_json::from_value(req)
                        .map_err(|_| "Invalid foreground signal.".to_string())?;
                    let now_dt = Local::now();
                    let mono_ms = boot.elapsed().as_millis() as u64;
                    let mut res = gate.record_foreground_with_rules(
                        &signal,
                        &rules,
                        now_dt.timestamp(),
                        mono_ms,
                    )?;
                    let events = gate.drain_events();
                    if !events.is_empty() {
                        for ev in &events {
                            stats.record_gate_event(ev, &now_dt);
                        }
                        if let Err(err) = stats.save(&stats_file) {
                            eprintln!("Could not save statistics: {err}");
                        }
                    }
                    let view = stats.view(rules.active_session_id(now_dt).as_deref(), &now_dt);
                    res["stats"] = json!(view);
                    prompt = Some(res);
                    return Ok(());
                }
                if req != json!({"type":"status"}) {
                    let now_dt = Local::now();
                    let now_ts = now_dt.timestamp();
                    let mono_ms = boot.elapsed().as_millis() as u64;
                    let req_type = req["type"].as_str().unwrap_or("").to_owned();
                    let was_focusing = rules.focusing(now_dt);
                    let decision = gate.check_with_clock(req, &rules, now_ts, mono_ms)?;
                    if matches!(
                        req_type.as_str(),
                        "editChoice" | "confirmPendingEdit" | "cancelPendingEdit"
                    ) {
                        if let Err(err) = gate.pending_edits.save(&pending_edits_file) {
                            eprintln!("Could not persist pending edits: {err}");
                        }
                    }
                    let events = gate.drain_events();
                    let action = match decision {
                        gate::Decision::Apply(a) => a,
                        gate::Decision::Prompt(mut value) => {
                            if !events.is_empty() {
                                for ev in &events {
                                    stats.record_gate_event(ev, &now_dt);
                                }
                                if let Err(err) = stats.save(&stats_file) {
                                    eprintln!("Could not save statistics: {err}");
                                }
                            }
                            let view = stats.view(rules.active_session_id(now_dt).as_deref(), &now_dt);
                            value["stats"] = json!(view);
                            prompt = Some(value);
                            return Ok(());
                        }
                    };
                    let mut next = rules.clone();
                    next.apply(action.clone(), now_ts)?;
                    write_atomic(&state_file, &serde_json::to_vec(&next).unwrap())
                        .map_err(|e| e.to_string())?;
                    if let Action::Break { minutes, site: Some(ref target) } = action {
                        daily_balances.record_access_allowance_grant(
                            target,
                            u64::from(minutes) * 60,
                            &next,
                            now_dt,
                        );
                        let _ = daily_balances.save(&daily_balances_file);
                    }
                    rules = next;
                    if !events.is_empty() {
                        for ev in &events {
                            stats.record_gate_event(ev, &now_dt);
                        }
                    }
                    stats.record_rule_action(&action, was_focusing, &now_dt);
                    if let Err(err) = stats.save(&stats_file) {
                        eprintln!("Could not save statistics: {err}");
                    }
                }
                Ok(())
            })();
            if let Err(error) = response {
                reply(&mut stream, json!({"error":error}));
            } else {
                request = Some(stream);
            }
        }
        let loop_now = Local::now();
        if daily_balances.rollover(&mut rules, loop_now) {
            let _ = write_atomic(&state_file, &serde_json::to_vec(&rules).unwrap());
            let _ = daily_balances.save(&daily_balances_file);
        }
        let exhausted_set = daily_balances.exhausted_targets(&rules, loop_now);
        let remaining_map = daily_balances.remaining_secs_map(&rules, loop_now);
        let resolution = (rules.schema_version >= SCHEMA_VERSION
            || !rules.focus_times.is_empty() || !exhausted_set.is_empty())
            .then(|| timeline::resolve(&rules, loop_now, &exhausted_set, &remaining_map));
        usage_protected = stats.can_record(stats::Metric::AppUsage)
            && resolution.as_ref().is_some_and(|res| {
                res.targets.iter().any(|target| {
                    target.target.starts_with("app:") && !target.unrestricted
                })
            });
        let sites = resolution.map_or_else(|| rules.blocked(loop_now), |res| res.blocked_sites);
        let pruned = last.elapsed() >= Duration::from_secs(60) && stats.prune(&loop_now);
        if applied.as_ref() != Some(&sites)
            || last.elapsed() >= Duration::from_secs(60)
            || problem.is_some()
        {
            problem = sync_hosts(&hosts, &sites, !sandbox).err();
            applied = Some(sites);
            last = Instant::now();
        }
        if pruned || (usage_dirty && usage_saved.elapsed() >= Duration::from_secs(30)) {
            usage_saved = Instant::now();
            match stats.save(&stats_file) {
                Ok(()) => usage_dirty = false,
                Err(err) => eprintln!("Could not save statistics: {err}"),
            }
        }
        if let Some(mut stream) = request {
            let now_dt = Local::now();
            let now_ts = now_dt.timestamp();
            let view = stats.view(rules.active_session_id(now_dt).as_deref(), &now_dt);
            let payload = prompt.unwrap_or_else(|| {
                let mut snap = snapshot_with_state(
                    &rules,
                    true,
                    problem.clone(),
                    Some(&view),
                    &exhausted_set,
                    &remaining_map,
                );
                snap["dailyLimitsView"] = json!(daily_balances.view(&rules, now_dt, true));
                snap["pendingEdits"] = json!(gate.pending_edits.view(&rules, now_ts));
                let ready_notes = gate.pending_edits.take_ready_notifications(&rules, now_ts);
                if !ready_notes.is_empty() {
                    if let Err(err) = gate.pending_edits.save(&pending_edits_file) {
                        eprintln!("Could not persist notified pending edits: {err}");
                    }
                    snap["readyPendingNotifications"] = json!(ready_notes);
                }
                snap
            });
            reply(&mut stream, payload);
        }
        // Sleep on the control socket until an edit, a minute boundary, or a timer expiry.
        let now = Local::now().timestamp_millis();
        let next_minute = (now.div_euclid(60_000) + 1) * 60_000;
        let deadline = rules
            .site_breaks
            .values()
            .copied()
            .chain([rules.focus_until, rules.break_until, rules.skipped_until])
            .chain(rules.focus_times.iter().map(|ft| ft.skipped_until))
            .chain(rules.active_pomodoro(now / 1000).map(|p| p.phase_end))
            .chain(timeline::next_schedule_transition(&rules, Local::now()))
            .map(|t| t.saturating_mul(1000))
            .filter(|t| *t > now)
            .fold(next_minute, i64::min);
        let timeout = if problem.is_some() {
            2000
        } else {
            (deadline - now).max(1) as i32
        };
        let mut pollfd = libc::pollfd {
            fd: listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe {
            libc::poll(&mut pollfd, 1, timeout);
        }
    }
}
fn reply(stream: &mut UnixStream, data: Value) {
    let _ = stream.write_all(data.to_string().as_bytes());
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
