//! Stats and streaks (SPEC 4.9, 4.10). Days run from the daily reset time (4:00 AM) to the
//! next, in local time. A day is kept when focus reaches the daily goal and no seal broke;
//! planned rest days never break the streak and count toward it.

use crate::engine::Locked;
use crate::{db, session, Shared};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use tauri::State;

pub const REST_DAYS_KEY: &str = "rest_days_mask";
const DEFAULT_GOAL_MIN: i64 = 120;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DayStatus {
    /// Before your first session: nothing to keep yet.
    None,
    Kept,
    /// A non-rest day under the goal: the streak resets.
    Missed,
    /// A seal broke: the streak resets.
    Broken,
    Rest,
    /// Today, not kept yet. Never breaks the streak.
    Today,
    Future,
}

/// What a day counts as. `rest` is a planned rest day; `before_start` is before any session.
pub fn day_status(focus_min: i64, broken: bool, rest: bool, goal_min: i64, when: std::cmp::Ordering, before_start: bool) -> DayStatus {
    use std::cmp::Ordering::*;
    if when == Greater {
        return DayStatus::Future;
    }
    if broken {
        return DayStatus::Broken;
    }
    if focus_min >= goal_min {
        return DayStatus::Kept;
    }
    if rest {
        return DayStatus::Rest;
    }
    if when == Equal {
        return DayStatus::Today;
    }
    if before_start {
        DayStatus::None
    } else {
        DayStatus::Missed
    }
}

/// (current, longest) from statuses oldest first, ending today. Never miss twice (v0.3.1): one
/// missed day holds the streak where it was (missing once doesn't slow a habit, Lally 2010, and a
/// reset tends to end the effort); a second in a row resets it. A broken seal always does.
pub fn streaks(statuses: &[DayStatus]) -> (i64, i64) {
    let (mut run, mut longest, mut missed) = (0i64, 0i64, 0);
    for s in statuses {
        match s {
            DayStatus::Kept | DayStatus::Rest => {
                run += 1;
                missed = 0;
            }
            DayStatus::Missed => {
                missed += 1;
                if missed >= 2 {
                    run = 0;
                }
            }
            DayStatus::Broken => {
                run = 0;
                missed = 0;
            }
            DayStatus::None | DayStatus::Today | DayStatus::Future => {}
        }
        longest = longest.max(run);
    }
    (run, longest)
}

/// The day before today was missed once: the streak holds, but only if today counts.
pub fn streak_at_risk(statuses: &[DayStatus]) -> bool {
    let past: Vec<&DayStatus> = statuses.iter().filter(|s| !matches!(s, DayStatus::Today | DayStatus::Future)).collect();
    matches!(past.as_slice(), [.., a, DayStatus::Missed] if **a != DayStatus::Missed) || matches!(past.as_slice(), [DayStatus::Missed])
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayStat {
    pub date: String,
    pub status: DayStatus,
    pub focus_min: i64,
    pub sessions: i64,
    pub attempts: i64,
    /// When the seal broke that day, for the tooltip.
    pub broken_at: Option<i64>,
    pub productive_min: i64,
    pub distracting_min: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tempted {
    /// Exe, site, or “keyword”.
    pub what: String,
    pub kind: String,
    pub count: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub from: String,
    pub to: String,
    pub goal_min: i64,
    pub rest_mask: i64,
    pub current_streak: i64,
    pub longest_streak: i64,
    /// Yesterday was missed: one more miss resets the streak ("Don't miss today").
    pub streak_at_risk: bool,
    pub days: Vec<DayStat>,
    pub kept: i64,
    pub broken: i64,
    pub missed: i64,
    pub focus_min: i64,
    pub attempts: i64,
    pub tempted: Vec<Tempted>,
    pub productive_min: i64,
    pub neutral_min: i64,
    pub distracting_min: i64,
    pub idle_min: i64,
}

/// Local day boundaries shifted by the reset time.
pub struct Days {
    reset: Duration,
}

impl Days {
    pub fn load(conn: &Connection) -> Self {
        let reset = db::get_setting(conn, "daily_reset_time")
            .ok()
            .flatten()
            .and_then(|t| NaiveTime::parse_from_str(&t, "%H:%M").ok())
            .unwrap_or(NaiveTime::MIN);
        Days { reset: Duration::seconds(i64::from(reset.num_seconds_from_midnight())) }
    }
    pub fn of(&self, ts_ms: i64) -> NaiveDate {
        DateTime::from_timestamp_millis(ts_ms).map(|t| (t.with_timezone(&Local) - self.reset).date_naive()).unwrap_or_default()
    }
}

fn key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

#[derive(Default, Clone)]
struct Tally {
    focus_ms: i64,
    sessions: i64,
    attempts: i64,
    broken_at: Option<i64>,
    productive_s: i64,
    distracting_s: i64,
}

/// A finished session, its focus counted once.
pub struct Focused {
    pub started_at: i64,
    /// Focus with downtime taken out, less any time a session started earlier already covered.
    pub focus_ms: i64,
    pub outcome: Option<String>,
    pub broken_at: Option<i64>,
    /// The running session (Stats only): counted today.
    pub live: bool,
}

/// The running session, for Stats: when it started, its focus so far, and now.
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub started_at: i64,
    pub focus_ms: i64,
    pub now: i64,
}

/// Another device's running seal (live_seal.rs, plan 3.5f): its span from start to now, its focus
/// so far as the budget. Dropped once the finished session with the same sync id is here.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteLive {
    pub sync_id: String,
    pub started_at: i64,
    pub focus_ms: i64,
    pub now: i64,
}

/// Every finished session in start order. One PC never runs two at once, but with sync, sessions
/// from two PCs can overlap; that time counts once (the plan, 2026-12-01). A later session is
/// credited at most for the focused time no earlier one covered.
pub fn focused_sessions(conn: &Connection) -> rusqlite::Result<Vec<Focused>> {
    focused_with(conn, None, &[])
}

/// Focus since `since`: finished sessions, this device's running one and other devices' running
/// seals, overlap counted once (Home's ruler and total while another device is sealed, 3.5f).
pub fn focus_ms_since_live(conn: &Connection, since: i64, live: Option<Live>, remote: &[RemoteLive]) -> rusqlite::Result<i64> {
    Ok(focused_with(conn, live.filter(|l| l.focus_ms > 0), remote)?.iter().filter(|s| s.live || s.started_at >= since).map(|s| s.focus_ms).sum())
}

/// When a session was focused: its span less its recorded idle stretches. Without any (pruned,
/// or never idle) it's the whole span, and the session's focus is placed from its start.
fn focused_spans(started_at: i64, ended_at: i64, idle: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut at = started_at;
    for &(from, to) in idle {
        let (from, to) = (from.max(started_at), to.min(ended_at));
        if to <= from || to <= at {
            continue;
        }
        if from > at {
            out.push((at, from));
        }
        at = at.max(to);
    }
    if at < ended_at {
        out.push((at, ended_at));
    }
    out
}

/// Takes up to `budget` of `spans` that `covered` (sorted, disjoint) doesn't already hold, from
/// the earliest on, and adds what it took to `covered`. Returns how much it took.
fn credit(covered: &mut Vec<(i64, i64)>, spans: &[(i64, i64)], mut budget: i64) -> i64 {
    let mut taken = Vec::new();
    for &(from, to) in spans {
        let mut at = from;
        for &(cf, ct) in covered.iter() {
            if budget <= 0 || at >= to {
                break;
            }
            if ct <= at {
                continue;
            }
            if cf > at {
                let end = cf.min(to).min(at + budget);
                taken.push((at, end));
                budget -= end - at;
            }
            at = at.max(ct);
        }
        if budget > 0 && at < to {
            let end = to.min(at + budget);
            taken.push((at, end));
            budget -= end - at;
        }
    }
    let got = taken.iter().map(|(f, t)| t - f).sum();
    covered.extend(taken);
    covered.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(covered.len());
    for &(f, t) in covered.iter() {
        match merged.last_mut() {
            Some(last) if f <= last.1 => last.1 = last.1.max(t),
            _ => merged.push((f, t)),
        }
    }
    *covered = merged;
    got
}

/// [`focused_sessions`] with the running session swept in too, so time a session from another
/// PC already covered isn't counted again while this one runs (review H4). Each session covers
/// only the stretches it was focused (its idle periods, synced with it, are left out), so a
/// session idle on one PC while another PC's ran isn't counted twice for the time after its
/// idle stretch either (sandbox test 3.9, 2026-12-03). Other devices' running seals (`remote`)
/// join as live entries too, unless their finished session is already here (3.5f).
fn focused_with(conn: &Connection, live: Option<Live>, remote: &[RemoteLive]) -> rusqlite::Result<Vec<Focused>> {
    let mut stmt = conn.prepare(
        "SELECT started_at, ended_at, MAX(0, MIN(planned_minutes * 60000, ended_at - started_at - idle_ms) - gap_ms), outcome, COALESCE(broken_at, ended_at), id
         FROM sessions WHERE ended_at IS NOT NULL ORDER BY started_at, id",
    )?;
    let mut rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get(3)?, r.get(4)?, Some(r.get::<_, i64>(5)?))))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut lives: Vec<(i64, i64, i64)> = live.map(|l| (l.started_at, l.now, l.focus_ms)).into_iter().collect();
    for r in remote.iter().filter(|r| r.focus_ms > 0) {
        let finished: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE sync_id = ?1 AND ended_at IS NOT NULL)", [&r.sync_id], |x| x.get(0))?;
        if !finished {
            lives.push((r.started_at, r.now, r.focus_ms));
        }
    }
    if !lives.is_empty() {
        for (started_at, now, focus_ms) in lives {
            rows.push((started_at, now.max(started_at), focus_ms, None, None, None));
        }
        // Stable: a running session goes after a finished one with the same start.
        rows.sort_by_key(|r| r.0);
    }
    let mut idle: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT session_id, started_at, ended_at FROM idle_periods WHERE session_id IS NOT NULL AND ended_at IS NOT NULL ORDER BY started_at")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))? {
            let (sid, from, to) = row?;
            idle.entry(sid).or_default().push((from, to));
        }
    }
    let mut covered: Vec<(i64, i64)> = Vec::new();
    let mut out = Vec::new();
    for (started_at, ended_at, focus, outcome, broken_at, id) in rows {
        let spans = focused_spans(started_at, ended_at, id.and_then(|i| idle.get(&i)).map_or(&[][..], |v| v.as_slice()));
        // Covered only as far as this session was focused: time it sat idle (the user moved to
        // another PC) or asleep is left for a session that was focused then (review H1).
        let credit = credit(&mut covered, &spans, focus);
        out.push(Focused { started_at, focus_ms: credit, outcome, broken_at, live: id.is_none() });
    }
    Ok(out)
}

/// Everything the Stats tab shows for `from..=to` (date keys). `live` is the running session,
/// its focus so far counted today.
pub fn overview(conn: &Connection, from: NaiveDate, to: NaiveDate, today: NaiveDate, live: Option<Live>) -> rusqlite::Result<Overview> {
    overview_with(conn, from, to, today, live, &[])
}

/// [`overview`] with other devices' running seals counted today too (3.5f).
pub fn overview_with(conn: &Connection, from: NaiveDate, to: NaiveDate, today: NaiveDate, live: Option<Live>, remote: &[RemoteLive]) -> rusqlite::Result<Overview> {
    let days = Days::load(conn);
    let goal_min = db::get_setting(conn, "daily_goal_min")?.and_then(|v| v.parse().ok()).filter(|g: &i64| *g > 0).unwrap_or(DEFAULT_GOAL_MIN);
    let rest_mask: i64 = db::get_setting(conn, REST_DAYS_KEY)?.and_then(|v| v.parse().ok()).unwrap_or(0);

    // Sessions, all time: the streak needs the whole history.
    let mut tally: BTreeMap<NaiveDate, Tally> = BTreeMap::new();
    for s in focused_with(conn, live.filter(|l| l.focus_ms > 0), remote)? {
        let Focused { started_at: started, focus_ms: focus, outcome, broken_at: broke, live } = s;
        let t = tally.entry(if live { today } else { days.of(started) }).or_default();
        t.focus_ms += focus;
        t.sessions += 1;
        if outcome.as_deref() == Some("broken") {
            let at = broke.unwrap_or(started);
            let bt = tally.entry(days.of(at)).or_default();
            bt.broken_at = Some(bt.broken_at.map_or(at, |b| b.min(at)));
        }
    }
    let mut stmt = conn.prepare("SELECT ts FROM blocked_attempts")?;
    for ts in stmt.query_map([], |r| r.get::<_, i64>(0))? {
        tally.entry(days.of(ts?)).or_default().attempts += 1;
    }

    // Activity is only kept for the retention window, so it's read for the range alone.
    let range_start = start_ms(&days, from);
    let range_end = start_ms(&days, to + Duration::days(1));
    let mut cats: HashMap<String, i64> = HashMap::new();
    let mut stmt = conn.prepare("SELECT ts, duration_s, category FROM activity WHERE ts >= ?1 AND ts < ?2")?;
    let rows = stmt.query_map(params![range_start, range_end], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))?;
    for row in rows {
        let (ts, secs, cat) = row?;
        let t = tally.entry(days.of(ts)).or_default();
        match cat.as_str() {
            "productive" => t.productive_s += secs,
            "distracting" => t.distracting_s += secs,
            _ => {}
        }
        *cats.entry(cat).or_default() += secs;
    }
    let idle_ms: Option<i64> = conn.query_row(
        "SELECT SUM(MIN(COALESCE(ended_at, ?3), ?2) - MAX(started_at, ?1)) FROM idle_periods
         WHERE started_at < ?2 AND COALESCE(ended_at, ?3) > ?1",
        params![range_start, range_end, session::now_ms()],
        |r| r.get(0),
    )?;

    // Walk every day from the first session (or the range start) to today for the streak.
    let first = tally.keys().next().copied().unwrap_or(from).min(from);
    let started = tally.iter().find(|(_, t)| t.sessions > 0).map(|(d, _)| *d);
    let status_of = |d: NaiveDate| {
        let t = tally.get(&d).cloned().unwrap_or_default();
        let rest = rest_mask & (1 << d.weekday().num_days_from_sunday()) != 0;
        day_status(t.focus_ms / 60_000, t.broken_at.is_some(), rest, goal_min, d.cmp(&today), started.map_or(true, |s| d < s))
    };
    let mut history = Vec::new();
    let mut d = first;
    while d <= today {
        history.push(status_of(d));
        d += Duration::days(1);
    }
    let (current_streak, longest_streak) = streaks(&history);
    let streak_at_risk = current_streak > 0 && streak_at_risk(&history);

    let mut out = Vec::new();
    let mut d = from;
    while d <= to {
        let t = tally.get(&d).cloned().unwrap_or_default();
        out.push(DayStat {
            date: key(d),
            status: status_of(d),
            focus_min: t.focus_ms / 60_000,
            sessions: t.sessions,
            attempts: t.attempts,
            broken_at: t.broken_at,
            productive_min: t.productive_s / 60,
            distracting_min: t.distracting_s / 60,
        });
        d += Duration::days(1);
    }

    let mut stmt = conn.prepare(
        "SELECT exe, kind, COUNT(*) AS n FROM blocked_attempts WHERE ts >= ?1 AND ts < ?2
         GROUP BY exe, kind ORDER BY n DESC, exe LIMIT 6",
    )?;
    let tempted = stmt
        .query_map(params![range_start, range_end], |r| Ok(Tempted { what: r.get(0)?, kind: r.get(1)?, count: r.get(2)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let count = |s: DayStatus| out.iter().filter(|x| x.status == s).count() as i64;
    Ok(Overview {
        from: key(from),
        to: key(to),
        goal_min,
        rest_mask,
        current_streak,
        longest_streak,
        streak_at_risk,
        kept: count(DayStatus::Kept),
        broken: count(DayStatus::Broken),
        missed: count(DayStatus::Missed),
        focus_min: out.iter().map(|x| x.focus_min).sum(),
        attempts: out.iter().map(|x| x.attempts).sum(),
        tempted,
        productive_min: cats.get("productive").copied().unwrap_or(0) / 60,
        neutral_min: cats.get("neutral").copied().unwrap_or(0) / 60,
        distracting_min: cats.get("distracting").copied().unwrap_or(0) / 60,
        idle_min: idle_ms.unwrap_or(0).max(0) / 60_000,
        days: out,
    })
}

/// When the planner day `d` starts, in ms.
pub fn start_ms(days: &Days, d: NaiveDate) -> i64 {
    use chrono::TimeZone;
    let local = d.and_time(NaiveTime::MIN) + days.reset;
    Local.from_local_datetime(&local).earliest().map(|t| t.timestamp_millis()).unwrap_or(0)
}

#[tauri::command]
pub fn stats_overview(shared: State<Shared>, sync: State<crate::live_run::State>, from: String, to: String) -> Result<Overview, String> {
    let parse = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|e| e.to_string());
    let (from, to) = (parse(&from)?, parse(&to)?);
    if to < from || (to - from).num_days() > 400 {
        return Err("That range is too long.".into());
    }
    let now = session::now_ms();
    let live = shared.engine.view().map(|v| Live { started_at: v.started_at, focus_ms: v.elapsed_ms.max(0), now });
    let remote = crate::live_seal::stats_entries(&sync.remote_seals(), now);
    let conn = shared.db.locked();
    let today = Days::load(&conn).of(now);
    overview_with(&conn, from, to, today, live, &remote).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;
    use DayStatus::*;

    #[test]
    fn days_count_by_the_goal_and_broken_seals() {
        assert_eq!(day_status(130, false, false, 120, Less, false), Kept);
        assert_eq!(day_status(90, false, false, 120, Less, false), Missed);
        assert_eq!(day_status(200, true, false, 120, Less, false), Broken, "a broken seal loses the day");
        assert_eq!(day_status(0, false, true, 120, Less, false), Rest);
        assert_eq!(day_status(130, false, true, 120, Less, false), Kept, "focus on a rest day still shows");
        assert_eq!(day_status(30, false, false, 120, Equal, false), Today);
        assert_eq!(day_status(120, false, false, 120, Equal, false), Kept);
        assert_eq!(day_status(0, false, false, 120, Less, true), None);
        assert_eq!(day_status(0, false, false, 120, Greater, false), Future);
    }

    #[test]
    fn streaks_count_kept_and_rest_days() {
        assert_eq!(streaks(&[None, None, Kept, Kept, Rest, Kept, Today]), (4, 4));
        // Never miss twice: one miss holds the run, two in a row reset it.
        assert_eq!(streaks(&[Kept, Kept, Kept, Missed, Kept, Today]), (4, 4));
        assert_eq!(streaks(&[Kept, Kept, Kept, Missed, Missed, Kept, Today]), (1, 3));
        assert_eq!(streaks(&[Kept, Missed, Kept, Missed, Kept]), (3, 3), "misses apart never reset");
        assert!(streak_at_risk(&[Kept, Kept, Missed, Today]));
        assert!(!streak_at_risk(&[Kept, Kept, Missed, Kept, Today]));
        assert!(!streak_at_risk(&[Kept, Missed, Missed, Today]), "already reset");
        assert_eq!(streaks(&[Kept, Broken, Kept, Kept]), (2, 2));
        assert_eq!(streaks(&[]), (0, 0));
    }

    fn fresh() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        db::prepare(&mut conn).unwrap();
        db::set_setting(&conn, "daily_reset_time", "00:00").unwrap();
        db::set_setting(&conn, "daily_goal_min", "60").unwrap();
        conn
    }

    /// Nothing running (`None` here is DayStatus::None).
    const IDLE: Option<Live> = Option::None;

    fn at(d: NaiveDate, hour: u32) -> i64 {
        use chrono::TimeZone;
        Local.from_local_datetime(&d.and_hms_opt(hour, 0, 0).unwrap()).earliest().unwrap().timestamp_millis()
    }

    fn session(conn: &Connection, start: i64, minutes: i64, outcome: &str) -> i64 {
        conn.execute(
            "INSERT INTO sessions (started_at, ended_at, planned_minutes, outcome, broken_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![start, start + minutes * 60_000, minutes.max(30), outcome, (outcome == "broken").then_some(start + minutes * 60_000)],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn overlapping_sessions_from_two_pcs_count_once() {
        let conn = fresh();
        let d = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        // Desk 9:00-10:00; laptop 9:30-10:30 (half under the desk's); laptop 9:40-9:50 (all under).
        session(&conn, at(d, 9), 60, "completed");
        session(&conn, at(d, 9) + 30 * 60_000, 60, "completed");
        session(&conn, at(d, 9) + 40 * 60_000, 10, "completed");
        let f: Vec<i64> = focused_sessions(&conn).unwrap().iter().map(|s| s.focus_ms / 60_000).collect();
        assert_eq!(f, vec![60, 30, 0], "start order: 9:00, 9:30 (half new), 9:40 (all covered)");
        let o = overview(&conn, d, d, d, IDLE).unwrap();
        assert_eq!(o.focus_min, 90, "9:00 to 10:30, once");
        // A gap in between counts nothing extra: 11:00-11:30 is all its own.
        session(&conn, at(d, 11), 30, "completed");
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 120);
    }

    #[test]
    fn moving_to_another_pc_mid_seal_still_counts_the_whole_time() {
        // Review H1: desk 9:00-11:00 sat idle from 9:30 while the laptop sealed 9:30-11:00.
        let conn = fresh();
        let d = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        let desk = session(&conn, at(d, 9), 120, "completed");
        conn.execute("UPDATE sessions SET idle_ms = 90 * 60000 WHERE id = ?1", [desk]).unwrap();
        session(&conn, at(d, 9) + 30 * 60_000, 90, "completed");
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 120);
        // The same with the desk asleep instead of idle.
        conn.execute("UPDATE sessions SET idle_ms = 0, gap_ms = 90 * 60000 WHERE id = ?1", [desk]).unwrap();
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 120);
    }

    #[test]
    fn time_after_an_idle_stretch_is_counted_once_too() {
        // Sandbox test 3.9: the desk sealed 9:00-11:00 and sat idle 9:10-10:00; the laptop sealed
        // 10:10-10:30, inside the desk's focused tail. The desk's 70 minutes hold it all.
        let conn = fresh();
        let d = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        let desk = session(&conn, at(d, 9), 120, "completed");
        conn.execute("UPDATE sessions SET idle_ms = 50 * 60000 WHERE id = ?1", [desk]).unwrap();
        conn.execute(
            "INSERT INTO idle_periods (started_at, ended_at, session_id) VALUES (?1, ?2, ?3)",
            params![at(d, 9) + 10 * 60_000, at(d, 10), desk],
        )
        .unwrap();
        session(&conn, at(d, 10) + 10 * 60_000, 20, "completed");
        let f: Vec<i64> = focused_sessions(&conn).unwrap().iter().map(|s| s.focus_ms / 60_000).collect();
        assert_eq!(f, vec![70, 0]);
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 70);
        // Without its idle stretch on record, the desk's focus is placed from its start, as before.
        conn.execute("DELETE FROM idle_periods", []).unwrap();
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 90);
    }

    #[test]
    fn a_running_session_counts_only_time_no_other_pc_covered() {
        // Review H4: the laptop sealed 9:00-9:40 and synced; the desk's session started 9:10
        // and has run 50 minutes. 9:00 to 10:00 is 60 minutes, not 40 + 50.
        let conn = fresh();
        let d = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        session(&conn, at(d, 9), 40, "completed");
        let live = Live { started_at: at(d, 9) + 10 * 60_000, focus_ms: 50 * 60_000, now: at(d, 10) };
        let o = overview(&conn, d, d, d, Some(live)).unwrap();
        assert_eq!(o.focus_min, 60);
        assert_eq!(o.days[0].sessions, 2);
        // Nothing running: just the laptop's.
        assert_eq!(overview(&conn, d, d, d, IDLE).unwrap().focus_min, 40);
    }

    #[test]
    fn another_devices_live_seal_counts_once_and_never_twice_once_it_finishes() {
        // Plan 3.5f: the laptop is sealed 9:30 to now (10:00), 30 minutes focused; this desk's
        // own seal runs 9:40 to now. Overlap counts once: 9:30 to 10:00 is 30 minutes.
        let conn = fresh();
        let d = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        let now = at(d, 10);
        let remote = vec![RemoteLive { sync_id: "lap1".into(), started_at: at(d, 9) + 30 * 60_000, focus_ms: 30 * 60_000, now }];
        let local = Live { started_at: at(d, 9) + 40 * 60_000, focus_ms: 20 * 60_000, now };
        let o = overview_with(&conn, d, d, d, Some(local), &remote).unwrap();
        assert_eq!(o.focus_min, 30);
        assert_eq!(focus_ms_since_live(&conn, at(d, 0), Some(local), &remote).unwrap(), 30 * 60_000);
        // The laptop alone, this desk open: its 30 minutes count live.
        assert_eq!(overview_with(&conn, d, d, d, IDLE, &remote).unwrap().focus_min, 30);
        // Its finished session arrives with the same sync id: the live entry is dropped.
        session(&conn, at(d, 9) + 30 * 60_000, 30, "completed");
        conn.execute("UPDATE sessions SET sync_id = 'lap1'", []).unwrap();
        let o = overview_with(&conn, d, d, d, IDLE, &remote).unwrap();
        assert_eq!((o.focus_min, o.days[0].sessions), (30, 1), "counted once, not twice");
        assert_eq!(focus_ms_since_live(&conn, at(d, 0), IDLE, &remote).unwrap(), 30 * 60_000);
    }

    #[test]
    fn builds_a_week_with_streak_attempts_and_activity() {
        let conn = fresh();
        let mon = NaiveDate::from_ymd_opt(2026, 9, 21).unwrap();
        let day = |n: i64| mon + Duration::days(n);
        // Mon kept, Tue kept, Wed short, Thu kept, Fri broken, Sat rest (planned), Sun today.
        db::set_setting(&conn, REST_DAYS_KEY, &(1 << 6).to_string()).unwrap();
        session(&conn, at(day(0), 9), 60, "completed");
        let tue = session(&conn, at(day(1), 9), 90, "completed");
        session(&conn, at(day(2), 9), 30, "completed");
        session(&conn, at(day(3), 9), 60, "completed");
        session(&conn, at(day(4), 9), 60, "completed");
        session(&conn, at(day(4), 14), 40, "broken");
        conn.execute("INSERT INTO blocked_attempts (session_id, ts, exe, kind) VALUES (?1, ?2, 'discord.exe', 'app')", params![tue, at(day(1), 10)]).unwrap();
        conn.execute("INSERT INTO blocked_attempts (session_id, ts, exe, kind) VALUES (?1, ?2, 'discord.exe', 'app')", params![tue, at(day(1), 11)]).unwrap();
        conn.execute("INSERT INTO blocked_attempts (session_id, ts, exe, kind) VALUES (?1, ?2, 'youtube.com', 'site')", params![tue, at(day(1), 12)]).unwrap();
        conn.execute("INSERT INTO activity (ts, exe, duration_s, category) VALUES (?1, 'code.exe', 3600, 'productive')", [at(day(1), 9)]).unwrap();
        conn.execute("INSERT INTO activity (ts, exe, duration_s, category) VALUES (?1, 'chrome.exe', 600, 'distracting')", [at(day(1), 13)]).unwrap();

        let o = overview(&conn, mon, day(6), day(6), Some(Live { started_at: at(day(6), 9), focus_ms: 20 * 60_000, now: at(day(6), 9) + 20 * 60_000 })).unwrap();
        let statuses: Vec<_> = o.days.iter().map(|d| d.status).collect();
        assert_eq!(statuses, vec![Kept, Kept, Missed, Kept, Broken, Rest, Today]);
        assert_eq!(o.days[1].focus_min, 90);
        assert_eq!(o.days[1].attempts, 3);
        assert_eq!(o.days[6].focus_min, 20, "the running session counts today");
        // Wednesday's one miss held the run (Mon, Tue, Thu: 3); broken Friday reset it; Saturday's rest counts.
        assert_eq!((o.current_streak, o.longest_streak), (1, 3));
        assert!(!o.streak_at_risk);
        assert_eq!((o.kept, o.broken, o.missed), (3, 1, 1));
        assert_eq!(o.tempted[0], Tempted { what: "discord.exe".into(), kind: "app".into(), count: 2 });
        assert_eq!((o.productive_min, o.distracting_min), (60, 10));
        assert_eq!(o.days[1].productive_min, 60);
    }
}
