pub mod gate;
mod groups;
mod sudoku;
use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Timelike};
pub use groups::{Group, GroupEdit, MacApp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fs,
    io::{Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    time::Duration as IoDuration,
};

pub const SERVICE: &str = "/Library/Application Support/Nomore";
pub const SOCKET: &str = "/var/run/io.github.rezayov.nomore.sock";
pub const PROTOCOL_VERSION: u64 = 7;

pub fn query(
    mut stream: UnixStream,
    action: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    stream
        .set_read_timeout(Some(IoDuration::from_secs(6)))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(action.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|e| e.to_string())?;
    let response: serde_json::Value =
        serde_json::from_reader(stream.take(200000)).map_err(|e| e.to_string())?;
    if let Some(error) = response["error"].as_str() {
        return Err(error.into());
    }
    Ok(response)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub enabled: bool,
    pub days: Vec<u32>, // Monday is zero.
    pub start: u32,
    pub end: u32,
}
impl Schedule {
    pub fn active<T: TimeZone>(&self, at: DateTime<T>) -> bool {
        if !self.enabled {
            return false;
        }
        let day = at.weekday().num_days_from_monday();
        let mins = at.hour() * 60 + at.minute();
        if self.start < self.end {
            self.days.contains(&day) && (self.start..self.end).contains(&mins)
        } else {
            (self.days.contains(&day) && mins >= self.start)
                || (self.days.contains(&((day + 6) % 7)) && mins < self.end)
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Math,
    Sudoku,
    Sudoku6,
    Sudoku9,
}

impl Step {
    pub fn sudoku_size(self) -> Option<sudoku::Size> {
        match self {
            Self::Math => None,
            Self::Sudoku => Some(sudoku::Size::Mini),
            Self::Sudoku6 => Some(sudoku::Size::Medium),
            Self::Sudoku9 => Some(sudoku::Size::Classic),
        }
    }

    pub fn is_sudoku(self) -> bool {
        self.sudoku_size().is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Pomodoro {
    pub started_at: i64,
    pub focus_minutes: u32,
    pub break_minutes: u32,
    pub sessions: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PomodoroKind {
    Focus,
    Break,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PomodoroState {
    pub kind: PomodoroKind,
    pub session: u32,
    pub sessions: u32,
    pub phase_start: i64,
    pub phase_end: i64,
    pub end: i64,
    pub focus_minutes: u32,
    pub break_minutes: u32,
}

impl Pomodoro {
    pub fn valid(&self) -> bool {
        (1..=120).contains(&self.focus_minutes)
            && (1..=60).contains(&self.break_minutes)
            && (1..=12).contains(&self.sessions)
    }

    pub fn end(&self) -> i64 {
        let focus = i64::from(self.focus_minutes) * 60;
        let rest = i64::from(self.break_minutes) * 60;
        let count = i64::from(self.sessions);
        self.started_at
            .saturating_add(count.saturating_mul(focus))
            .saturating_add((count - 1).max(0).saturating_mul(rest))
    }

    pub fn state(&self, now: i64) -> Option<PomodoroState> {
        if !self.valid() || now < self.started_at {
            return None;
        }
        let end = self.end();
        if now >= end {
            return None;
        }
        let focus = i64::from(self.focus_minutes) * 60;
        let rest = i64::from(self.break_minutes) * 60;
        let cycle = focus + rest;
        let elapsed = now - self.started_at;
        let index = (elapsed / cycle).min(i64::from(self.sessions) - 1);
        let offset = elapsed - index * cycle;
        let session = (index + 1) as u32;
        let (kind, phase_start, phase_end) = if offset < focus || session == self.sessions {
            let start = self.started_at + index * cycle;
            (PomodoroKind::Focus, start, start + focus)
        } else {
            let start = self.started_at + index * cycle + focus;
            (PomodoroKind::Break, start, start + rest)
        };
        Some(PomodoroState {
            kind,
            session,
            sessions: self.sessions,
            phase_start,
            phase_end,
            end,
            focus_minutes: self.focus_minutes,
            break_minutes: self.break_minutes,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    #[serde(default)]
    pub strict_mode: bool,
    #[serde(default)]
    pub sequence: Vec<Step>,
    #[serde(default = "default_blanks")]
    pub blanks: u8,
    #[serde(default = "default_count")]
    pub questions: u8,
    #[serde(default = "default_level")]
    pub difficulty: u8,
    #[serde(default)]
    pub groups: Vec<Group>,
    pub sites: Vec<String>,
    pub schedule: Schedule,
    #[serde(default)]
    pub skipped_until: i64,
    pub focus_until: i64,
    #[serde(default)]
    pub pomodoro: Option<Pomodoro>,
    pub break_until: i64,
    pub site_breaks: BTreeMap<String, i64>,
}
fn default_blanks() -> u8 {
    8
}
fn default_count() -> u8 {
    3
}
fn default_level() -> u8 {
    7
}
impl Default for Rules {
    fn default() -> Self {
        let groups = groups::starter_groups(None);
        Self {
            strict_mode: false,
            sequence: vec![],
            blanks: default_blanks(),
            questions: default_count(),
            difficulty: default_level(),
            sites: groups[0].sites.clone(),
            groups,
            schedule: Schedule {
                enabled: true,
                days: (0..5).collect(),
                start: 540,
                end: 1020,
            },
            skipped_until: 0,
            focus_until: 0,
            pomodoro: None,
            break_until: 0,
            site_breaks: BTreeMap::new(),
        }
    }
}
pub fn domain(raw: &str) -> Result<String, String> {
    let input = raw.trim();
    let err = || "Enter a website such as example.com.".to_owned();
    if input.len() > 2048 || input.chars().any(|c| c.is_whitespace() || c == '\\') {
        return Err(err());
    }
    let url = url::Url::parse(
        if input.contains("://") {
            input.to_owned()
        } else {
            format!("https://{input}")
        }
        .as_str(),
    )
    .map_err(|_| err())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(err());
    }
    let Some(url::Host::Domain(host)) = url.host() else {
        return Err(err());
    };
    let host = host
        .trim_end_matches('.')
        .strip_prefix("www.")
        .unwrap_or(host.trim_end_matches('.'));
    if host.len() > 253
        || !host.contains('.')
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || !host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return Err(err());
    }
    Ok(host.into())
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    Strict {
        enabled: bool,
    },
    Lock {
        sequence: Vec<Step>,
        difficulty: u8,
        blanks: u8,
    },
    Math {
        questions: u8,
        difficulty: u8,
    },
    Group {
        change: GroupEdit,
    },
    Add {
        site: String,
    },
    Remove {
        site: String,
    },
    Schedule {
        schedule: Schedule,
    },
    Focus {
        minutes: u32,
    },
    #[serde(rename_all = "camelCase")]
    Pomodoro {
        focus_minutes: u32,
        break_minutes: u32,
        sessions: u32,
    },
    Break {
        minutes: u32,
        site: Option<String>,
    },
    Resume {
        site: Option<String>,
    },
    EndFocus,
    FinishEarly,
    ResumeHours,
}
impl Rules {
    pub fn steps(&self) -> Vec<Step> {
        if self.sequence.is_empty() {
            vec![Step::Math; self.questions.clamp(1, 10) as usize]
        } else {
            self.sequence.clone()
        }
    }
    pub fn apply(&mut self, action: Action, now: i64) -> Result<(), String> {
        let at = Local
            .timestamp_opt(now, 0)
            .single()
            .ok_or("Invalid local time.")?;
        let until = |minutes: u32| {
            if (1..=240).contains(&minutes) {
                Ok(now + i64::from(minutes) * 60)
            } else {
                Err("Choose a duration from 1 to 240 minutes.")
            }
        };
        self.ensure_groups();
        match action {
            Action::Strict { enabled } => self.strict_mode = enabled,
            Action::Lock {
                sequence,
                difficulty,
                blanks,
            } => {
                if !(1..=10).contains(&sequence.len())
                    || !(1..=10).contains(&difficulty)
                    || !matches!(blanks, 6 | 8 | 10)
                {
                    return Err(
                        "Choose 1–10 steps, math level 1–10 and a valid Sudoku size.".into(),
                    );
                }
                self.questions = sequence.len() as u8;
                self.sequence = sequence;
                self.difficulty = difficulty;
                self.blanks = blanks;
            }
            Action::Math {
                questions,
                difficulty,
            } => {
                if !(1..=10).contains(&questions) || !(1..=10).contains(&difficulty) {
                    return Err("Choose values between 1 and 10.".into());
                }
                self.sequence.clear();
                self.questions = questions;
                self.difficulty = difficulty;
            }
            Action::Group { change } => self.edit_group(change, at)?,
            Action::Add { site } => self.edit_group(
                GroupEdit::AddSites {
                    id: self.groups[0].id,
                    sites: vec![site],
                },
                at,
            )?,
            Action::Remove { site } => {
                for group in &mut self.groups {
                    group.sites.retain(|s| s != &site);
                }
                self.site_breaks.remove(&site);
                self.sites = self.enabled_items(now, false);
            }
            Action::Schedule { schedule } => {
                if schedule.start >= 1440
                    || schedule.end >= 1440
                    || schedule.start == schedule.end
                    || schedule.days.is_empty()
                    || schedule.days.len() > 7
                    || schedule.days.iter().any(|d| *d > 6)
                {
                    return Err("Choose at least one day and different start and end times.".into());
                }
                if self.schedule != schedule {
                    for g in &mut self.groups {
                        g.choice_until = 0;
                    }
                    self.schedule = schedule;
                    self.skipped_until = 0;
                    let end = self.session_end(at).unwrap_or(now);
                    self.break_until = self.break_until.min(end);
                    for deadline in self.site_breaks.values_mut() {
                        *deadline = (*deadline).min(end);
                    }
                }
            }
            Action::Focus { minutes } => {
                if !self.focusing(at) {
                    for g in &mut self.groups {
                        g.choice_until = 0;
                    }
                }
                self.focus_until = until(minutes)?;
                self.pomodoro = None;
                self.break_until = 0;
                self.site_breaks.clear();
            }
            Action::Pomodoro {
                focus_minutes,
                break_minutes,
                sessions,
            } => {
                let next = Pomodoro {
                    started_at: now,
                    focus_minutes,
                    break_minutes,
                    sessions,
                };
                if !next.valid() {
                    return Err(
                        "Choose 1–120 min focus, 1–60 min breaks, and 1–12 sessions.".into(),
                    );
                }
                if !self.focusing(at) {
                    for g in &mut self.groups {
                        g.choice_until = 0;
                    }
                }
                self.focus_until = 0;
                self.pomodoro = Some(next);
                self.break_until = 0;
                self.site_breaks.clear();
            }
            Action::EndFocus => {
                self.focus_until = 0;
                self.pomodoro = None;
                if !self.scheduled(at) {
                    for g in &mut self.groups {
                        g.choice_until = 0;
                    }
                    self.break_until = 0;
                    self.site_breaks.clear();
                }
            }
            Action::FinishEarly => {
                if !self.scheduled(at) {
                    return Err("These working hours have already ended.".into());
                }
                self.skipped_until = self
                    .transition(at)
                    .ok_or("Could not find the end of these working hours.")?;
                self.focus_until = 0;
                self.pomodoro = None;
                self.break_until = 0;
                self.site_breaks.clear();
                for g in &mut self.groups {
                    g.choice_until = 0;
                }
            }
            Action::ResumeHours => {
                self.skipped_until = 0;
            }
            Action::Break { minutes, site } => {
                let end =
                    until(minutes)?.min(self.session_end(at).ok_or("This session has ended.")?);
                if let Some(d) = site {
                    if !self.enabled_items(now, d.starts_with("app:")).contains(&d) {
                        return Err("This site has been removed.".into());
                    }
                    self.site_breaks.insert(d, end);
                } else {
                    self.break_until = end;
                }
            }
            Action::Resume { site } => {
                if let Some(d) = site {
                    self.site_breaks.remove(&d);
                } else {
                    self.break_until = 0;
                }
            }
        }
        self.site_breaks.retain(|_, t| *t > now);
        Ok(())
    }
    pub fn active_pomodoro(&self, now: i64) -> Option<PomodoroState> {
        self.pomodoro.as_ref()?.state(now)
    }
    pub fn in_pomodoro_break(&self, now: i64) -> bool {
        self.active_pomodoro(now)
            .is_some_and(|p| p.kind == PomodoroKind::Break)
    }
    pub fn manual_end(&self, now: i64) -> i64 {
        let pomo_end = self.active_pomodoro(now).map(|p| p.end).unwrap_or(0);
        self.focus_until.max(pomo_end)
    }
    pub fn focusing(&self, at: DateTime<Local>) -> bool {
        let now = at.timestamp();
        self.scheduled(at) || self.manual_end(now) > now
    }
    pub fn strict_until(&self, at: DateTime<Local>) -> Option<i64> {
        self.strict_mode.then(|| self.session_end(at)).flatten()
    }
    pub fn scheduled(&self, at: DateTime<Local>) -> bool {
        at.timestamp() >= self.skipped_until && self.schedule.active(at)
    }
    pub fn session_end(&self, at: DateTime<Local>) -> Option<i64> {
        let now = at.timestamp();
        let manual = self.manual_end(now);
        if manual > now {
            let end = Local.timestamp_opt(manual, 0).single()?;
            return if self.scheduled(end) {
                self.transition(end)
            } else {
                Some(manual)
            };
        }
        if self.scheduled(at) {
            self.transition(at)
        } else {
            None
        }
    }
    pub fn blocked(&self, at: DateTime<Local>) -> Vec<String> {
        let now = at.timestamp();
        if !self.focusing(at) || self.break_until > now || self.in_pomodoro_break(now) {
            return vec![];
        }
        self.enabled_items(now, false)
            .iter()
            .filter(|s| self.site_breaks.get(*s).copied().unwrap_or(0) <= now)
            .cloned()
            .collect()
    }
    // Walk real minutes so clock changes and overnight shifts use the system's local timezone.
    pub fn transition(&self, at: DateTime<Local>) -> Option<i64> {
        let active = self.schedule.active(at);
        if !self.schedule.enabled {
            return None;
        }
        let minute = at.with_second(0)?.with_nanosecond(0)?;
        (1..=8 * 1440)
            .map(|m| minute + Duration::minutes(m))
            .find(|t| self.schedule.active(*t) != active)
            .map(|t| t.timestamp())
    }
}
pub fn hostnames(sites: &[String]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for s in sites {
        names.insert(s.clone());
        names.insert(format!("www.{s}"));
        let aliases: &[&str] = match s.as_str() {
            "x.com" | "twitter.com" => &[
                "x.com",
                "www.x.com",
                "twitter.com",
                "www.twitter.com",
                "mobile.twitter.com",
                "mobile.x.com",
                "api.x.com",
                "api.twitter.com",
            ],
            "reddit.com" => &[
                "old.reddit.com",
                "new.reddit.com",
                "sh.reddit.com",
                "np.reddit.com",
                "m.reddit.com",
                "oauth.reddit.com",
                "i.reddit.com",
                "redd.it",
            ],
            "instagram.com" => &[
                "m.instagram.com",
                "i.instagram.com",
                "instagr.am",
                "www.instagr.am",
            ],
            _ => &[],
        };
        names.extend(aliases.iter().map(|s| s.to_string()));
    }
    names
}
const START: &str = "# >>> Nomore website blocking >>>";
const END: &str = "# <<< Nomore website blocking <<<";
pub fn hosts_content(original: &str, sites: &[String]) -> Result<String, String> {
    let mut kept = String::new();
    let mut inside = false;
    for line in original.split_inclusive('\n') {
        match line.trim_end_matches(['\r', '\n']) {
            START if !inside => inside = true,
            END if inside => inside = false,
            START | END => return Err("Conflicting Nomore markers in the hosts file.".into()),
            _ if !inside => kept.push_str(line),
            _ => {}
        }
    }
    if inside {
        return Err("Incomplete Nomore section in the hosts file.".into());
    }
    if !sites.is_empty() {
        if !kept.is_empty() && !kept.ends_with('\n') {
            kept.push('\n');
        }
        kept += START;
        kept.push('\n');
        for name in hostnames(sites) {
            kept += &format!("0.0.0.0 {name}\n:: {name}\n");
        }
        kept += END;
        kept.push('\n');
    }
    Ok(kept)
}
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let temp = path.with_extension(format!("fokus-{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        if let Ok(meta) = fs::metadata(path) {
            f.set_permissions(meta.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
pub fn load_rules(path: &Path) -> Result<Rules, String> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    if data.len() > 120_000 {
        return Err("Rules file is too large.".into());
    }
    let mut rules: Rules = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if rules.sites.len() > 256 || rules.sites.iter().any(|s| domain(s).as_ref() != Ok(s)) {
        return Err("Invalid website list.".into());
    }
    if rules.sequence.len() > 10 || !matches!(rules.blanks, 6 | 8 | 10) {
        return Err("Invalid lock sequence.".into());
    }
    let mut check = Rules::default();
    check.apply(
        Action::Schedule {
            schedule: rules.schedule.clone(),
        },
        0,
    )?;
    rules.ensure_groups();
    Ok(rules)
}
pub fn snapshot(rules: &Rules, ready: bool, problem: Option<String>) -> serde_json::Value {
    let now = Local::now();
    let scheduled = rules.scheduled(now);
    let skipped = rules.skipped_until > now.timestamp() && rules.schedule.active(now);
    let transition = rules.transition(now);
    let next_start = if skipped {
        Local
            .timestamp_opt(rules.skipped_until, 0)
            .single()
            .and_then(|end| rules.transition(end))
    } else if !scheduled {
        transition
    } else {
        None
    };
    let mut view = rules.clone();
    view.ensure_groups();
    view.sites = view.enabled_items(now.timestamp(), false);
    let pomodoro = rules.active_pomodoro(now.timestamp());
    let apps: Vec<_> = if ready
        && rules.focusing(now)
        && rules.break_until <= now.timestamp()
        && !rules.in_pomodoro_break(now.timestamp())
    {
        view.enabled_items(now.timestamp(), true)
            .into_iter()
            .filter(|id| rules.site_breaks.get(id).copied().unwrap_or(0) <= now.timestamp())
            .collect()
    } else {
        vec![]
    };
    serde_json::json!({"version":PROTOCOL_VERSION,"strictUntil":if ready { rules.strict_until(now) } else { None },"blockedApps":apps, "rules":view,"pomodoro":pomodoro,"ready":ready,"problem":problem,"now":now.timestamp(),"scheduled":scheduled,
      "skipped":skipped,"nextStart":next_start,"sessionEnd":rules.session_end(now),"transition":transition,
      "blocked":if ready && problem.is_none(){rules.blocked(now)}else{vec![]}})
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    #[test]
    fn overnight_shift_belongs_to_start_day() {
        let s = Schedule {
            enabled: true,
            days: vec![4],
            start: 1320,
            end: 360,
        };
        let tz = FixedOffset::east_opt(0).unwrap();
        for (day, h, active) in [
            (6, 21, false),
            (6, 22, true),
            (7, 5, true),
            (7, 6, false),
            (7, 22, false),
        ] {
            assert_eq!(
                s.active(tz.with_ymd_and_hms(2026, 11, day, h, 0, 0).unwrap()),
                active
            );
        }
    }
    #[test]
    fn rules_cannot_inject_host_entries() {
        for bad in [
            "localhost",
            "127.0.0.1",
            "x.com\nanything",
            "http://foo@x.com",
            "file:///tmp",
            "*.example.com",
            "https://-bad.com",
        ] {
            assert!(domain(bad).is_err(), "{bad}");
        }
        assert_eq!(
            domain("HTTPS://www.Reddit.com/r/work").unwrap(),
            "reddit.com"
        );
        let mut r = Rules::default();
        assert!(r
            .apply(
                Action::Add {
                    site: "www.x.com".into()
                },
                0
            )
            .is_err());
    }
    #[test]
    fn only_the_owned_hosts_section_changes() {
        let original = "# custom\r\n127.0.0.1 localhost\n";
        let blocked = hosts_content(original, &["reddit.com".into()]).unwrap();
        assert!(blocked.contains(":: old.reddit.com\n"));
        assert_eq!(
            hosts_content(&blocked, &["reddit.com".into()]).unwrap(),
            blocked
        );
        assert_eq!(hosts_content(&blocked, &[]).unwrap(), original);
        assert!(hosts_content(&format!("{START}\n"), &[]).is_err());
    }
    #[test]
    fn early_finish_applies_to_one_overnight_shift() {
        let mut r = Rules::default();
        r.schedule = Schedule {
            enabled: true,
            days: vec![0, 1],
            start: 22 * 60,
            end: 6 * 60,
        };
        let t = Local.with_ymd_and_hms(2026, 11, 10, 1, 0, 0).unwrap();
        assert!(r.scheduled(t));
        r.apply(Action::FinishEarly, t.timestamp()).unwrap();
        assert_eq!(r.skipped_until, (t + Duration::hours(5)).timestamp());
        assert!(r.blocked(t).is_empty());
        assert_eq!(r.blocked(t + Duration::hours(21)), r.sites);
        r.apply(Action::ResumeHours, t.timestamp()).unwrap();
        assert_eq!(r.blocked(t), r.sites);
    }
    #[test]
    fn short_session_caps_break_and_preserves_other_exceptions() {
        let t = Local.with_ymd_and_hms(2026, 11, 9, 16, 58, 0).unwrap();
        let mut r = Rules::default();
        r.apply(
            Action::Break {
                minutes: 30,
                site: Some("x.com".into()),
            },
            t.timestamp(),
        )
        .unwrap();
        assert_eq!(r.site_breaks["x.com"], t.timestamp() + 120);
        r.apply(
            Action::Break {
                minutes: 30,
                site: None,
            },
            t.timestamp(),
        )
        .unwrap();
        assert_eq!(r.break_until, t.timestamp() + 120);
        r.apply(Action::Resume { site: None }, t.timestamp())
            .unwrap();
        assert_eq!(
            r.blocked(t),
            r.sites
                .iter()
                .filter(|s| *s != "x.com")
                .cloned()
                .collect::<Vec<_>>()
        );
        assert!(r
            .apply(
                Action::Add {
                    site: "twitter.com".into()
                },
                t.timestamp()
            )
            .is_err());
    }

    #[test]
    fn breaks_expire_without_a_window_or_restart() {
        let t = Local::now();
        let mut r = Rules::default();
        r.schedule.enabled = false;
        r.focus_until = t.timestamp() + 3600;
        r.apply(
            Action::Break {
                minutes: 5,
                site: Some("x.com".into()),
            },
            t.timestamp(),
        )
        .unwrap();
        assert_eq!(
            r.blocked(t),
            r.sites
                .iter()
                .filter(|s| *s != "x.com")
                .cloned()
                .collect::<Vec<_>>()
        );
        assert_eq!(r.blocked(t + Duration::minutes(5)), r.sites);
        r.apply(
            Action::Break {
                minutes: 10,
                site: None,
            },
            t.timestamp(),
        )
        .unwrap();
        assert!(r.blocked(t + Duration::minutes(9)).is_empty());
        assert_eq!(r.blocked(t + Duration::minutes(10)), r.sites);
        assert!(r.blocked(t + Duration::hours(1)).is_empty());
    }

    #[test]
    fn pomodoro_alternates_focus_and_break_phases_until_completion() {
        let t = Local.with_ymd_and_hms(2026, 11, 9, 10, 0, 0).unwrap();
        let mut r = Rules::default();
        r.schedule.enabled = false;
        assert!(r
            .apply(
                Action::Pomodoro {
                    focus_minutes: 0,
                    break_minutes: 5,
                    sessions: 4,
                },
                t.timestamp(),
            )
            .is_err());
        r.apply(
            Action::Pomodoro {
                focus_minutes: 25,
                break_minutes: 5,
                sessions: 3,
            },
            t.timestamp(),
        )
        .unwrap();

        // Session 1 focus: [0, 25)
        let s1 = r.active_pomodoro(t.timestamp()).unwrap();
        assert_eq!(s1.kind, PomodoroKind::Focus);
        assert_eq!(s1.session, 1);
        assert_eq!(s1.sessions, 3);
        assert_eq!(r.blocked(t), r.sites);
        assert_eq!(r.blocked(t + Duration::minutes(24)), r.sites);

        // Break 1 between session 1 and 2: [25, 30)
        let b1 = r
            .active_pomodoro((t + Duration::minutes(25)).timestamp())
            .unwrap();
        assert_eq!(b1.kind, PomodoroKind::Break);
        assert_eq!(b1.session, 1);
        assert!(r.blocked(t + Duration::minutes(25)).is_empty());
        assert!(r.blocked(t + Duration::minutes(29)).is_empty());

        // Session 2 focus: [30, 55)
        let s2 = r
            .active_pomodoro((t + Duration::minutes(30)).timestamp())
            .unwrap();
        assert_eq!(s2.kind, PomodoroKind::Focus);
        assert_eq!(s2.session, 2);
        assert_eq!(r.blocked(t + Duration::minutes(30)), r.sites);

        // Break 2 between session 2 and 3: [55, 60)
        let b2 = r
            .active_pomodoro((t + Duration::minutes(55)).timestamp())
            .unwrap();
        assert_eq!(b2.kind, PomodoroKind::Break);
        assert_eq!(b2.session, 2);
        assert!(r.blocked(t + Duration::minutes(55)).is_empty());

        // Session 3 focus (final, no trailing break): [60, 85)
        let s3 = r
            .active_pomodoro((t + Duration::minutes(60)).timestamp())
            .unwrap();
        assert_eq!(s3.kind, PomodoroKind::Focus);
        assert_eq!(s3.session, 3);
        assert_eq!(r.blocked(t + Duration::minutes(84)), r.sites);

        // Complete at minute 85
        assert!(r
            .active_pomodoro((t + Duration::minutes(85)).timestamp())
            .is_none());
        assert!(r.blocked(t + Duration::minutes(85)).is_empty());
        assert!(!r.focusing(t + Duration::minutes(85)));
    }
}
