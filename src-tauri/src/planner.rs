//! Routines and one-time items (SPEC 4.12). Routines repeat on weekdays (the spec's daily
//! goals); one-time items are todos on a date. Expanding routines into days happens in the UI
//! (src/lib/planner.ts), where the local calendar lives; this module stores and validates.

use crate::session::now_ms;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: i64,
    pub title: String,
    pub sort: i64,
    pub profile_id: Option<i64>,
    pub active: bool,
    /// Bit 0 = Sunday ... bit 6 = Saturday.
    pub days_mask: i64,
    /// 'HH:MM', or None for anytime.
    pub time: Option<String>,
    pub duration_min: Option<i64>,
    /// On Google Calendar. Off until you turn it on: routines are routine (v0.3.2).
    pub on_calendar: bool,
    /// A counter: the number tracker its amounts go to. None for a plain checkbox routine.
    pub tracker_id: Option<i64>,
    /// A counter's daily goal, in the tracker's unit.
    pub goal_amount: Option<f64>,
    /// Whether each counter entry asks for a note: "required", "optional", or "off".
    pub note_mode: String,
    /// Daily sessions required for non-counter checkbox routines (default 1). Done only at full completion.
    pub sessions_per_day: i64,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineDraft {
    #[serde(default)]
    pub id: Option<i64>,
    pub title: String,
    #[serde(default)]
    pub profile_id: Option<i64>,
    #[serde(default = "yes")]
    pub active: bool,
    pub days_mask: i64,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub duration_min: Option<i64>,
    #[serde(default)]
    pub tracker_id: Option<i64>,
    #[serde(default)]
    pub goal_amount: Option<f64>,
    #[serde(default)]
    pub note_mode: Option<String>,
    /// Left out, an edit keeps what the routine had, and a new routine starts off.
    #[serde(default)]
    pub on_calendar: Option<bool>,
    /// Daily sessions for non-counter checkbox routines. None keeps existing/defaults to 1.
    #[serde(default)]
    pub sessions_per_day: Option<i64>,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: i64,
    pub title: String,
    /// 'YYYY-MM-DD'
    pub due_date: String,
    pub due_time: Option<String>,
    pub duration_min: Option<i64>,
    pub profile_id: Option<i64>,
    pub done: bool,
    /// Order among a day's untimed items (Home's drag order).
    pub sort: i64,
    /// Pending: no day yet, parked on the week whose Monday is `due_date`.
    pub undated: bool,
    /// A thought parked mid-seal (v0.3.1): the session it came from.
    pub parked_from: Option<i64>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TodoDraft {
    #[serde(default)]
    pub id: Option<i64>,
    pub title: String,
    pub due_date: String,
    #[serde(default)]
    pub due_time: Option<String>,
    #[serde(default)]
    pub duration_min: Option<i64>,
    #[serde(default)]
    pub profile_id: Option<i64>,
    /// Some(true) parks it on a week (Pending), Some(false) gives it its day; None keeps it as is.
    #[serde(default)]
    pub undated: Option<bool>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineCheck {
    pub routine_id: i64,
    pub date: String,
    /// Completed sessions for the day (0..routine.sessions_per_day). Legacy rows migrate as 1.
    pub completed: i64,
}

pub fn valid_time(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && t[..2].parse::<u32>().is_ok_and(|h| h < 24)
        && t[3..].parse::<u32>().is_ok_and(|m| m < 60)
        && b[..2].iter().chain(&b[3..]).all(u8::is_ascii_digit)
}

pub fn valid_date(d: &str) -> bool {
    let parts: Vec<&str> = d.split('-').collect();
    parts.len() == 3
        && parts[0].len() == 4
        && parts[1].len() == 2
        && parts[2].len() == 2
        && parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit()))
        && parts[1].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m))
        && parts[2].parse::<u32>().is_ok_and(|d| (1..=31).contains(&d))
}

fn check_common(title: &str, time: &Option<String>, duration: Option<i64>) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Give it a name.".into());
    }
    if let Some(t) = time {
        if !valid_time(t) {
            return Err(format!("{t} is not a time."));
        }
    }
    if let Some(d) = duration {
        if !(5..=480).contains(&d) {
            return Err("Length must be between 5 minutes and 8 hours.".into());
        }
    }
    Ok(title.to_string())
}

// --- routines ---

fn routine_row(r: &rusqlite::Row) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: r.get(0)?,
        title: r.get(1)?,
        sort: r.get(2)?,
        profile_id: r.get(3)?,
        active: r.get::<_, i64>(4)? != 0,
        days_mask: r.get(5)?,
        time: r.get(6)?,
        duration_min: r.get(7)?,
        on_calendar: r.get::<_, i64>(11)? != 0,
        tracker_id: r.get(8)?,
        goal_amount: r.get(9)?,
        note_mode: r.get(10)?,
        sessions_per_day: r.get::<_, i64>(12).unwrap_or(1),
    })
}

const ROUTINE_COLS: &str = "id, name, sort, profile_id, active, days_mask, time, duration_min, tracker_id, goal_amount, note_mode, on_calendar, sessions_per_day";
const NOTE_MODES: &[&str] = &["required", "optional", "off"];

/// A counter needs a number tracker and a goal above zero.
fn check_counter(conn: &Connection, d: &RoutineDraft) -> Result<(), String> {
    let Some(tracker) = d.tracker_id else { return Ok(()) };
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM trackers WHERE id = ?1", [tracker], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    match kind.as_deref() {
        None => return Err("That tracker no longer exists.".into()),
        Some("number") => {}
        Some(_) => return Err("A counter needs a number tracker.".into()),
    }
    if !d.goal_amount.is_some_and(|g| g.is_finite() && g > 0.0) {
        return Err("Set a daily goal above zero.".into());
    }
    Ok(())
}

pub fn list_routines(conn: &Connection) -> rusqlite::Result<Vec<Routine>> {
    let mut stmt = conn.prepare(&format!("SELECT {ROUTINE_COLS} FROM daily_goals ORDER BY sort, created_at, sync_id, id"))?;
    let rows = stmt.query_map([], routine_row)?;
    rows.collect()
}

fn get_routine(conn: &Connection, id: i64) -> Result<Routine, String> {
    conn.query_row(&format!("SELECT {ROUTINE_COLS} FROM daily_goals WHERE id = ?1"), [id], routine_row)
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "That routine no longer exists.".into())
}

pub fn save_routine(conn: &Connection, d: RoutineDraft) -> Result<Routine, String> {
    let title = check_common(&d.title, &d.time, d.duration_min)?;
    if !(1..=127).contains(&d.days_mask) {
        return Err("Pick at least one day.".into());
    }
    check_counter(conn, &d)?;
    let note_mode = d.note_mode.clone().unwrap_or_else(|| "optional".into());
    if !NOTE_MODES.contains(&note_mode.as_str()) {
        return Err(format!("{note_mode} is not a note setting."));
    }
    let sessions = match d.sessions_per_day {
        Some(s) if s >= 1 => s,
        Some(_) => return Err("Sessions per day must be at least 1.".into()),
        None => match d.id {
            Some(id) => get_routine(conn, id).map(|r| r.sessions_per_day).unwrap_or(1),
            None => 1,
        },
    };
    // ponytail: sessions/day applies to non-counter checkbox routines only; counters stay 1.
    let sessions_per_day = if d.tracker_id.is_some() { 1 } else { sessions };
    let goal = d.tracker_id.and(d.goal_amount);
    let id = match d.id {
        Some(id) => {
            get_routine(conn, id)?;
            conn.execute(
                "UPDATE daily_goals SET name = ?1, profile_id = ?2, active = ?3, days_mask = ?4, time = ?5, duration_min = ?6,
                 tracker_id = ?7, goal_amount = ?8, note_mode = ?9, on_calendar = COALESCE(?10, on_calendar), sessions_per_day = ?11 WHERE id = ?12",
                params![title, d.profile_id, d.active as i64, d.days_mask, d.time, d.duration_min, d.tracker_id, goal, note_mode, d.on_calendar.map(i64::from), sessions_per_day, id],
            )
            .map_err(|e| e.to_string())?;
            id
        }
        None => {
            let sort: i64 = conn
                .query_row("SELECT COALESCE(MAX(sort), -1) + 1 FROM daily_goals", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO daily_goals (name, sort, profile_id, active, days_mask, time, duration_min, created_at, tracker_id, goal_amount, note_mode, on_calendar, sessions_per_day)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![title, sort, d.profile_id, d.active as i64, d.days_mask, d.time, d.duration_min, now_ms(), d.tracker_id, goal, note_mode, d.on_calendar.unwrap_or(false) as i64, sessions_per_day],
            )
            .map_err(|e| e.to_string())?;
            conn.last_insert_rowid()
        }
    };
    get_routine(conn, id)
}

pub fn delete_routine(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM daily_goals WHERE id = ?1", [id])?;
    Ok(())
}

pub fn list_checks(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<RoutineCheck>> {
    let mut stmt = conn.prepare("SELECT goal_id, date, COALESCE(completed, 1) FROM daily_goal_checks WHERE date BETWEEN ?1 AND ?2")?;
    let rows = stmt.query_map([from, to], |r| Ok(RoutineCheck { routine_id: r.get(0)?, date: r.get(1)?, completed: r.get(2)? }))?;
    rows.collect()
}

/// Sets routine progress for one day (0..sessions_per_day). 0 clears the check row.
pub fn set_routine_progress(conn: &Connection, id: i64, date: &str, completed: i64) -> Result<(), String> {
    if !valid_date(date) {
        return Err(format!("{date} is not a date."));
    }
    let routine = get_routine(conn, id)?;
    let target = routine.sessions_per_day.max(1);
    let completed = completed.clamp(0, target);
    let r = if completed <= 0 {
        conn.execute("DELETE FROM daily_goal_checks WHERE goal_id = ?1 AND date = ?2", params![id, date])
    } else {
        conn.execute(
            "INSERT INTO daily_goal_checks (goal_id, date, done_at, completed) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(goal_id, date) DO UPDATE SET done_at = CASE WHEN excluded.completed >= ?5 THEN COALESCE(daily_goal_checks.done_at, excluded.done_at) ELSE daily_goal_checks.done_at END, completed = excluded.completed",
            params![id, date, now_ms(), completed, target],
        )
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// Compatibility wrapper: bool done maps to 0 or full target.
pub fn set_routine_done(conn: &Connection, id: i64, date: &str, done: bool) -> Result<(), String> {
    let routine = get_routine(conn, id)?;
    set_routine_progress(conn, id, date, if done { routine.sessions_per_day.max(1) } else { 0 })
}

// --- one-time items ---

fn todo_row(r: &rusqlite::Row) -> rusqlite::Result<Todo> {
    Ok(Todo {
        id: r.get(0)?,
        title: r.get(1)?,
        due_date: r.get(2)?,
        due_time: r.get(3)?,
        duration_min: r.get(4)?,
        profile_id: r.get(5)?,
        done: r.get::<_, Option<i64>>(6)?.is_some(),
        sort: r.get(7)?,
        undated: r.get::<_, i64>(8)? != 0,
        parked_from: r.get(9)?,
    })
}

const TODO_COLS: &str = "id, title, due_date, due_time, duration_min, profile_id, done_at, sort, undated, parked_session";

pub fn list_todos(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<Vec<Todo>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {TODO_COLS} FROM todos WHERE due_date BETWEEN ?1 AND ?2 ORDER BY due_date, due_time IS NULL, due_time, sort, created_at, sync_id, id"
    ))?;
    let rows = stmt.query_map([from, to], todo_row)?;
    rows.collect()
}

fn get_todo(conn: &Connection, id: i64) -> Result<Todo, String> {
    conn.query_row(&format!("SELECT {TODO_COLS} FROM todos WHERE id = ?1"), [id], todo_row)
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "That item no longer exists.".into())
}

pub fn save_todo(conn: &Connection, mut d: TodoDraft) -> Result<Todo, String> {
    let undated = match (d.undated, d.id) {
        (Some(u), _) => u,
        (None, Some(id)) => get_todo(conn, id)?.undated,
        (None, None) => false,
    };
    // A pending item has no day, so no time either.
    if undated {
        d.due_time = None;
    }
    let title = check_common(&d.title, &d.due_time, d.duration_min)?;
    if !valid_date(&d.due_date) {
        return Err(format!("{} is not a date.", d.due_date));
    }
    let now = now_ms();
    let id = match d.id {
        Some(id) => {
            get_todo(conn, id)?;
            conn.execute(
                "UPDATE todos SET title = ?1, due_date = ?2, due_time = ?3, duration_min = ?4, profile_id = ?5, updated_at = ?6, undated = ?7 WHERE id = ?8",
                params![title, d.due_date, d.due_time, d.duration_min, d.profile_id, now, undated as i64, id],
            )
            .map_err(|e| e.to_string())?;
            id
        }
        None => {
            // New items go to the end of their day.
            let sort: i64 = conn
                .query_row("SELECT COALESCE(MAX(sort), -1) + 1 FROM todos WHERE due_date = ?1", [&d.due_date], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO todos (title, due_date, due_time, duration_min, profile_id, updated_at, created_at, sort, undated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
                params![title, d.due_date, d.due_time, d.duration_min, d.profile_id, now, sort, undated as i64],
            )
            .map_err(|e| e.to_string())?;
            conn.last_insert_rowid()
        }
    };
    get_todo(conn, id)
}

pub fn set_todo_done(conn: &Connection, id: i64, done: bool) -> Result<Todo, String> {
    get_todo(conn, id)?;
    let now = now_ms();
    conn.execute(
        "UPDATE todos SET done_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![done.then_some(now), now, id],
    )
    .map_err(|e| e.to_string())?;
    get_todo(conn, id)
}

pub fn delete_todo(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM todos WHERE id = ?1", [id])?;
    Ok(())
}

/// Saves a drag order: each id's sort becomes its position. Ids not listed keep theirs.
fn reorder(conn: &Connection, table: &str, ids: &[i64]) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare(&format!("UPDATE {table} SET sort = ?1 WHERE id = ?2"))?;
        for (i, id) in ids.iter().enumerate() {
            stmt.execute(params![i as i64, id])?;
        }
    }
    tx.commit()
}

/// Routines in the order given (the Routines page and Home's Routines column).
pub fn reorder_routines(conn: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    reorder(conn, "daily_goals", ids)
}

/// One day's items in the order given (Home's Today column).
pub fn reorder_todos(conn: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    reorder(conn, "todos", ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn fresh() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        db::prepare(&mut conn).unwrap();
        conn.execute("INSERT INTO profiles (id, name, created_at) VALUES (1, 'Interview Prep', 0)", []).unwrap();
        conn
    }

    fn routine(title: &str, mask: i64, time: Option<&str>) -> RoutineDraft {
        RoutineDraft { title: title.into(), days_mask: mask, time: time.map(Into::into), active: true, ..Default::default() }
    }

    #[test]
    fn two_devices_list_the_same_todos_in_the_same_order() {
        // Each device made one at the end of the same day (sort 0 on both) and got the other's
        // later, so their local ids run in opposite orders. The list mustn't follow those ids.
        let rows = [("Made on A", 5, "a-sync"), ("Made on B", 7, "b-sync")];
        let titles = |order: [usize; 2]| {
            let conn = fresh();
            for i in order {
                let (title, made, sync) = rows[i];
                conn.execute(
                    "INSERT INTO todos (title, due_date, sort, created_at, updated_at, sync_id) VALUES (?1, '2026-12-03', 0, ?2, ?2, ?3)",
                    params![title, made, sync],
                )
                .unwrap();
            }
            list_todos(&conn, "2026-12-03", "2026-12-03").unwrap().into_iter().map(|t| t.title).collect::<Vec<_>>()
        };
        assert_eq!(titles([0, 1]), titles([1, 0]));
        assert_eq!(titles([1, 0]), ["Made on A", "Made on B"]);
    }

    #[test]
    fn validates_times_and_dates() {
        assert!(valid_time("07:30") && valid_time("23:59") && valid_time("00:00"));
        assert!(!valid_time("24:00") && !valid_time("7:30") && !valid_time("07:60") && !valid_time("ab:cd"));
        assert!(valid_date("2026-09-29") && !valid_date("2026-13-01") && !valid_date("2026-9-29") && !valid_date("yesterday"));
    }

    #[test]
    fn saves_edits_and_orders_routines() {
        let conn = fresh();
        let gym = save_routine(&conn, RoutineDraft { profile_id: Some(1), duration_min: Some(60), ..routine(" Gym ", 0b0101010, Some("07:00")) }).unwrap();
        assert_eq!((gym.title.as_str(), gym.days_mask, gym.time.as_deref(), gym.sort), ("Gym", 42, Some("07:00"), 0));
        let neet = save_routine(&conn, routine("NeetCode daily", 127, None)).unwrap();
        assert_eq!(neet.sort, 1);
        assert!(!gym.on_calendar, "routines start off Google Calendar");
        let shown = save_routine(&conn, RoutineDraft { id: Some(gym.id), on_calendar: Some(true), ..routine("Gym", 0b0101010, Some("07:00")) }).unwrap();
        assert!(shown.on_calendar);
        let edited = save_routine(&conn, RoutineDraft { id: Some(gym.id), ..routine("Gym", 0b0010100, Some("06:30")) }).unwrap();
        assert!(edited.on_calendar, "an edit that leaves it out keeps it");
        assert_eq!((edited.days_mask, edited.time.as_deref(), edited.profile_id), (20, Some("06:30"), None));
        assert_eq!(list_routines(&conn).unwrap().iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), vec!["Gym", "NeetCode daily"]);

        for bad in [routine("", 1, None), routine("x", 0, None), routine("x", 128, None), routine("x", 1, Some("25:00"))] {
            assert!(save_routine(&conn, bad).is_err());
        }
        assert!(save_routine(&conn, RoutineDraft { duration_min: Some(2), ..routine("x", 1, None) }).is_err());
    }

    #[test]
    fn checks_off_one_day_of_a_routine() {
        let conn = fresh();
        let r = save_routine(&conn, routine("Weigh-in", 0b0010010, Some("08:00"))).unwrap();
        assert_eq!(r.sessions_per_day, 1);
        set_routine_done(&conn, r.id, "2026-09-28", true).unwrap();
        set_routine_done(&conn, r.id, "2026-09-28", true).unwrap(); // idempotent
        set_routine_done(&conn, r.id, "2026-10-01", true).unwrap();
        assert_eq!(list_checks(&conn, "2026-09-28", "2026-09-30").unwrap(), vec![RoutineCheck { routine_id: r.id, date: "2026-09-28".into(), completed: 1 }]);
        set_routine_done(&conn, r.id, "2026-09-28", false).unwrap();
        assert!(list_checks(&conn, "2026-09-28", "2026-09-30").unwrap().is_empty());
        assert!(set_routine_done(&conn, r.id, "not-a-date", true).is_err());
        delete_routine(&conn, r.id).unwrap();
        assert!(list_checks(&conn, "2026-01-01", "2026-12-31").unwrap().is_empty(), "checks cascade with the routine");
    }

    #[test]
    fn tracks_daily_sessions_progress() {
        let conn = fresh();
        let r = save_routine(&conn, RoutineDraft { sessions_per_day: Some(2), ..routine("Apply", 127, None) }).unwrap();
        assert_eq!(r.sessions_per_day, 2);
        set_routine_progress(&conn, r.id, "2026-09-28", 1).unwrap();
        assert_eq!(list_checks(&conn, "2026-09-28", "2026-09-28").unwrap(), vec![RoutineCheck { routine_id: r.id, date: "2026-09-28".into(), completed: 1 }]);
        set_routine_progress(&conn, r.id, "2026-09-28", 5).unwrap(); // clamps to target
        assert_eq!(list_checks(&conn, "2026-09-28", "2026-09-28").unwrap()[0].completed, 2);
        set_routine_progress(&conn, r.id, "2026-09-28", 0).unwrap();
        assert!(list_checks(&conn, "2026-09-28", "2026-09-28").unwrap().is_empty());
    }

    #[test]
    fn one_time_items() {
        let conn = fresh();
        let mock = save_todo(
            &conn,
            TodoDraft { title: "Mock interview".into(), due_date: "2026-10-01".into(), due_time: Some("14:00".into()), duration_min: Some(60), profile_id: Some(1), ..Default::default() },
        )
        .unwrap();
        let untimed = save_todo(&conn, TodoDraft { title: "Pay rent".into(), due_date: "2026-10-01".into(), ..Default::default() }).unwrap();
        save_todo(&conn, TodoDraft { title: "Later".into(), due_date: "2026-10-09".into(), ..Default::default() }).unwrap();
        let week: Vec<_> = list_todos(&conn, "2026-09-28", "2026-10-04").unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(week, vec!["Mock interview", "Pay rent"], "timed first, then untimed");
        assert!(set_todo_done(&conn, untimed.id, true).unwrap().done);
        assert!(!set_todo_done(&conn, untimed.id, false).unwrap().done);
        let moved = save_todo(&conn, TodoDraft { id: Some(mock.id), title: "Mock interview".into(), due_date: "2026-10-02".into(), ..Default::default() }).unwrap();
        assert_eq!((moved.due_date.as_str(), moved.due_time), ("2026-10-02", None));
        assert!(save_todo(&conn, TodoDraft { title: "x".into(), due_date: "tomorrow".into(), ..Default::default() }).is_err());
        delete_todo(&conn, moved.id).unwrap();
        assert!(set_todo_done(&conn, moved.id, true).is_err());
    }

    #[test]
    fn keeps_a_drag_order() {
        let conn = fresh();
        let day = |t: &str| TodoDraft { title: t.into(), due_date: "2026-10-01".into(), ..Default::default() };
        let a = save_todo(&conn, day("Pay rent")).unwrap();
        let b = save_todo(&conn, day("Call mom")).unwrap();
        let c = save_todo(&conn, day("Groceries")).unwrap();
        assert_eq!((a.sort, b.sort, c.sort), (0, 1, 2), "new items go to the end of their day");
        reorder_todos(&conn, &[c.id, a.id, b.id]).unwrap();
        let titles: Vec<_> = list_todos(&conn, "2026-10-01", "2026-10-01").unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, vec!["Groceries", "Pay rent", "Call mom"]);

        let gym = save_routine(&conn, routine("Gym", 127, None)).unwrap();
        let read = save_routine(&conn, routine("Read", 127, None)).unwrap();
        reorder_routines(&conn, &[read.id, gym.id]).unwrap();
        let order: Vec<_> = list_routines(&conn).unwrap().into_iter().map(|r| r.title).collect();
        assert_eq!(order, vec!["Read", "Gym"]);
    }

    #[test]
    fn counters_need_a_number_tracker_and_a_goal() {
        let conn = fresh();
        conn.execute("INSERT INTO trackers (id, name, unit, kind) VALUES (7, 'Protein', 'g', 'number'), (8, 'Mood', '', 'scale')", []).unwrap();
        let counter = |tracker: i64, goal: Option<f64>| RoutineDraft { tracker_id: Some(tracker), goal_amount: goal, note_mode: Some("required".into()), ..routine("Protein", 127, None) };
        assert!(save_routine(&conn, counter(7, None)).is_err(), "needs a goal");
        assert!(save_routine(&conn, counter(7, Some(0.0))).is_err());
        assert!(save_routine(&conn, counter(8, Some(5.0))).is_err(), "needs a number tracker");
        let r = save_routine(&conn, counter(7, Some(150.0))).unwrap();
        assert_eq!((r.tracker_id, r.goal_amount, r.note_mode.as_str()), (Some(7), Some(150.0), "required"));
        // A plain routine: no goal kept, notes default to optional.
        let plain = save_routine(&conn, RoutineDraft { goal_amount: Some(3.0), ..routine("Gym", 127, None) }).unwrap();
        assert_eq!((plain.tracker_id, plain.goal_amount, plain.note_mode.as_str()), (None, None, "optional"));
        assert!(save_routine(&conn, RoutineDraft { note_mode: Some("sometimes".into()), ..routine("Read", 127, None) }).is_err());
        // Deleting the tracker turns it back into a plain routine.
        conn.execute("DELETE FROM trackers WHERE id = 7", []).unwrap();
        assert_eq!(list_routines(&conn).unwrap().iter().find(|x| x.id == r.id).unwrap().tracker_id, None);
    }

    #[test]
    fn parks_items_on_a_week() {
        let conn = fresh();
        let p = save_todo(
            &conn,
            TodoDraft { title: "Renew passport".into(), due_date: "2026-09-28".into(), due_time: Some("10:00".into()), undated: Some(true), ..Default::default() },
        )
        .unwrap();
        assert!(p.undated);
        assert_eq!(p.due_time, None, "pending items have no time");
        // An edit that doesn't say keeps it pending; giving it a day schedules it.
        let kept = save_todo(&conn, TodoDraft { id: Some(p.id), title: "Renew passport".into(), due_date: "2026-09-28".into(), ..Default::default() }).unwrap();
        assert!(kept.undated);
        let day = save_todo(&conn, TodoDraft { id: Some(p.id), title: "Renew passport".into(), due_date: "2026-10-01".into(), undated: Some(false), ..Default::default() }).unwrap();
        assert_eq!((day.undated, day.due_date.as_str()), (false, "2026-10-01"));
    }
}
