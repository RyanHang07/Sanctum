//! Cross-device sync: what syncs and how changes are recorded (docs/decisions/2026-12-01-cross-device-sync.md).
//!
//! One description of what syncs ([`TABLES`], [`SYNCED_SETTINGS`]), and the triggers built from it
//! that record each change to a synced row in `sync_changes`. The triggers record only while
//! `sync_control.enabled` is on (sync turned on in My Account); `live.rs` sends what they record.
//!
//! Local INTEGER ids never leave this PC. A row is known everywhere by its `sync_id` (rows that
//! could be created twice with nothing to tell them apart) or by its natural key (rows that are
//! the same thing wherever they're made: a routine's check for a day, a distraction, a setting).
//! References to other rows are written into the log as those keys, at the moment of the change.

use rusqlite::{Connection, OptionalExtension};

/// What the account can choose to share, each a switch in Setup › Devices, all on by default
/// (decided 2026-12-02). Grouped so no category links to one that can be off without it:
/// History links to Focus (a session's task and profile), so it sits under Focus, and Planner,
/// Trackers and Focus setup link to each other, so they are one switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Focus and planning: profiles, distractions, quiet hours, pause mode, tasks, routines,
    /// trackers and check-ins.
    Focus,
    /// History and stats: sessions, activity and how it's classified. Off whenever Focus is.
    History,
    Notes,
    /// Pages, and the journal's lock and PIN.
    Journal,
    /// The daily goal, the day's reset, rest days, the week's target and the Tomorrow tab.
    Goals,
    /// Themes and sounds.
    Appearance,
    /// How Sanctum closes, shrinks while focusing, and Do not disturb.
    Behavior,
    /// Safeguards and who you are, under no switch: the emergency unlock (one a day across your
    /// PCs), the partner's weekly email, your name, onboarding, and the switches themselves.
    Always,
}

/// The categories with a switch, in the order Setup shows them.
pub const SWITCHES: &[Category] =
    &[Category::Focus, Category::History, Category::Notes, Category::Journal, Category::Goals, Category::Appearance, Category::Behavior];

impl Category {
    /// Its name in the `sync_off` setting and to the frontend.
    pub fn id(self) -> &'static str {
        match self {
            Category::Focus => "focus",
            Category::History => "history",
            Category::Notes => "notes",
            Category::Journal => "journal",
            Category::Goals => "goals",
            Category::Appearance => "appearance",
            Category::Behavior => "behavior",
            Category::Always => "always",
        }
    }

    pub fn from_id(id: &str) -> Option<Category> {
        SWITCHES.iter().copied().find(|c| c.id() == id)
    }
}

/// Each switch is its own setting, "sync_off_<id>", '1' while that category is off for the whole
/// account. Synced, under no switch; one per category, so two PCs flipping different switches
/// at once both count (review G1).
pub const K_OFF_PREFIX: &str = "sync_off_";

pub fn off_key(c: Category) -> String {
    format!("{K_OFF_PREFIX}{}", c.id())
}

/// The setting is one of the switches.
pub fn is_switch(name: &str) -> bool {
    name.strip_prefix(K_OFF_PREFIX).is_some_and(|id| Category::from_id(id).is_some())
}

/// The switches stored off, in Setup's order (History only if its own switch is off).
pub fn stored_off(conn: &Connection) -> rusqlite::Result<Vec<Category>> {
    let mut out = Vec::new();
    for c in SWITCHES {
        let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = ?1", [off_key(*c)], |r| r.get(0)).optional()?;
        if v.as_deref() == Some("1") {
            out.push(*c);
        }
    }
    Ok(out)
}

/// The categories this account doesn't sync right now. History is off whenever Focus is.
pub fn off(conn: &Connection) -> rusqlite::Result<Vec<Category>> {
    let mut out = stored_off(conn)?;
    if out.contains(&Category::Focus) && !out.contains(&Category::History) {
        out.push(Category::History);
    }
    Ok(out)
}

/// The category a logged change belongs to: a setting's own, or its table's.
pub fn category_of(tbl: &str, row_key: &str) -> Option<Category> {
    if tbl == "settings" {
        let name = serde_json::from_str::<Vec<String>>(row_key).ok()?.into_iter().next()?;
        return SYNCED_SETTINGS.iter().find(|(k, _)| *k == name).map(|(_, c)| *c);
    }
    synced_table(tbl).map(|s| s.category)
}

/// How a synced row is known on every PC.
#[derive(Clone, Copy, Debug)]
pub enum Key {
    /// A random `sync_id` column, filled on insert.
    SyncId,
    /// These columns, in order (references resolved to the referenced row's key).
    Natural(&'static [&'static str]),
}

/// A column holding a reference to another row, written into the log as that row's key.
#[derive(Clone, Copy, Debug)]
pub enum Ref {
    /// `col` holds the local id of a row in this table.
    Row(&'static str),
    /// `sessions.task_id`: a todo or a routine, by `task_kind`.
    Task,
    /// A JSON array of local ids in this table (`checkins.tracker_ids`).
    JsonIds(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Synced {
    pub category: Category,
    pub key: Key,
    /// Columns that never sync (this PC's state), besides `id`, `sync_id` and `device_id`.
    pub skip: &'static [&'static str],
    pub refs: &'static [(&'static str, Ref)],
    /// Only rows matching this (over `{r}`, the row) sync. A row that comes to match is sent whole.
    pub only: Option<&'static str>,
    /// Recorded by triggers. Off for activity: its open row changes every 2 s, so closed rows are
    /// sent in batches instead (phase 1.5).
    pub triggers: bool,
    /// The row records which PC it happened on (`device_id`, filled on insert).
    pub device: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Class {
    Sync(Synced),
    /// This PC only.
    Local,
    /// Rebuilt here from elsewhere (the Google Calendar cache).
    Derived,
    /// Sync's own bookkeeping.
    Internal,
}

const fn synced(category: Category, key: Key) -> Synced {
    Synced { category, key, skip: &[], refs: &[], only: None, triggers: true, device: false }
}

/// Every table in the database. A table that isn't here fails `every_table_is_classified`, so
/// each new migration decides whether its table syncs.
pub const TABLES: &[(&str, Class)] = &[
    ("profiles", Class::Sync(Synced { skip: &["allowlist_mode"], ..synced(Category::Focus, Key::SyncId) })),
    (
        "profile_rules",
        Class::Sync(Synced {
            skip: &["path"],
            refs: &[("profile_id", Ref::Row("profiles"))],
            ..synced(Category::Focus, Key::Natural(&["profile_id", "kind", "value"]))
        }),
    ),
    ("distractions", Class::Sync(Synced { skip: &["path"], ..synced(Category::Focus, Key::Natural(&["kind", "value"])) })),
    (
        "distraction_allows",
        Class::Sync(Synced {
            refs: &[("distraction_id", Ref::Row("distractions"))],
            ..synced(Category::Focus, Key::Natural(&["distraction_id", "prefix"]))
        }),
    ),
    (
        "classification_rules",
        // How activity is labeled (Setup › Activity): History, with the activity it labels.
        Class::Sync(Synced { only: Some("{r}.source = 'user'"), ..synced(Category::History, Key::Natural(&["match_kind", "pattern"])) }),
    ),
    (
        "classification_exceptions",
        Class::Sync(Synced {
            refs: &[("profile_id", Ref::Row("profiles"))],
            ..synced(Category::History, Key::Natural(&["profile_id", "match_kind", "pattern"]))
        }),
    ),
    (
        "daily_goals",
        Class::Sync(Synced {
            // Google links sync (3.5d): whichever PC holds the calendar lease carries on from them.
            refs: &[("profile_id", Ref::Row("profiles")), ("tracker_id", Ref::Row("trackers"))],
            ..synced(Category::Focus, Key::SyncId)
        }),
    ),
    (
        "daily_goal_checks",
        Class::Sync(Synced { refs: &[("goal_id", Ref::Row("daily_goals"))], ..synced(Category::Focus, Key::Natural(&["goal_id", "date"])) }),
    ),
    (
        "todos",
        Class::Sync(Synced {
            // `parked_session` tags a thought with the seal it was parked from, for that seal's
            // own screen on the PC running it; that seal doesn't sync until it ends, and History
            // can be off while tasks sync (2026-12-02), so the tag stays here.
            skip: &["parked_session"],
            refs: &[("profile_id", Ref::Row("profiles"))],
            ..synced(Category::Focus, Key::SyncId)
        }),
    ),
    ("trackers", Class::Sync(synced(Category::Focus, Key::SyncId))),
    (
        "tracker_entries",
        Class::Sync(Synced {
            refs: &[("tracker_id", Ref::Row("trackers")), ("checkin_id", Ref::Row("checkins"))],
            ..synced(Category::Focus, Key::SyncId)
        }),
    ),
    ("checkins", Class::Sync(Synced { refs: &[("tracker_ids", Ref::JsonIds("trackers"))], ..synced(Category::Focus, Key::SyncId) })),
    (
        "checkin_log",
        Class::Sync(Synced { refs: &[("checkin_id", Ref::Row("checkins"))], ..synced(Category::Focus, Key::Natural(&["checkin_id", "date"])) }),
    ),
    // `noteimg:<id>` inside `doc` is rewritten to the image's sha when changes are sent (phase 3).
    ("notes", Class::Sync(Synced { skip: &["share_token", "share_expires_at", "share_key", "share_images"], ..synced(Category::Notes, Key::SyncId) })),
    ("note_images", Class::Sync(synced(Category::Notes, Key::Natural(&["sha"])))),
    ("journal_days", Class::Sync(synced(Category::Journal, Key::Natural(&["date"])))),
    ("weekly_reviews", Class::Sync(synced(Category::Goals, Key::Natural(&["week"])))),
    (
        "sessions",
        Class::Sync(Synced {
            // Only ended sessions sync: an unfinished one is this PC's seal, and another PC must
            // never resume it (session.rs unended_row, guard.rs open_session).
            skip: &["last_seen_at", "last_seen_uptime"],
            refs: &[("profile_id", Ref::Row("profiles")), ("task_id", Ref::Task)],
            only: Some("{r}.ended_at IS NOT NULL"),
            device: true,
            ..synced(Category::History, Key::SyncId)
        }),
    ),
    (
        "activity",
        Class::Sync(Synced {
            refs: &[("session_id", Ref::Row("sessions"))],
            triggers: false,
            device: true,
            ..synced(Category::History, Key::SyncId)
        }),
    ),
    (
        "idle_periods",
        Class::Sync(Synced {
            refs: &[("session_id", Ref::Row("sessions"))],
            // An idle stretch still going is this PC's own; it goes once it ends.
            only: Some("{r}.ended_at IS NOT NULL"),
            triggers: false,
            device: true,
            ..synced(Category::History, Key::SyncId)
        }),
    ),
    // Each setting's category is its own (SYNCED_SETTINGS, category_of).
    ("settings", Class::Sync(Synced { only: Some(SETTINGS_ONLY), ..synced(Category::Always, Key::Natural(&["key"])) })),
    // Counts only (decided 2026-12-01): the counts ride on each ended session.
    ("blocked_attempts", Class::Local),
    ("unlock_attempts", Class::Local),
    ("tamper_events", Class::Local),
    ("quiet_pauses", Class::Local),
    ("pause_events", Class::Local),
    ("gcal_outbox", Class::Local),
    ("gcal_calendars", Class::Derived),
    ("gcal_events", Class::Derived),
    ("sync_control", Class::Internal),
    ("sync_changes", Class::Internal),
    ("sync_held", Class::Internal),
    ("sync_meta", Class::Internal),
    ("sync_tombstones", Class::Internal),
    ("sync_alias", Class::Internal),
    ("sync_waiting", Class::Internal),
    ("sync_paused", Class::Internal),
];

/// Settings that sync, each with its category. Any other key stays on this PC: window and
/// startup state, the guard, Google and partner state, `device_id`, and internal flags.
pub const SYNCED_SETTINGS: &[(&str, Category)] = &[
    ("daily_goal_min", Category::Goals),
    ("daily_reset_time", Category::Goals),
    ("rest_days_mask", Category::Goals),
    ("week_target_min", Category::Goals),
    ("weekly_recap", Category::Goals),
    ("recap_seen_week", Category::Goals),
    ("tomorrow_tab", Category::Goals),
    ("tomorrow_mark_before", Category::Goals),
    ("checkin_on_startup", Category::Focus),
    ("home_layout", Category::Focus),
    ("week_view", Category::Focus),
    ("distraction_suggestions_dismissed", Category::Focus),
    ("quiet_hours", Category::Focus),
    ("pause_mode", Category::Focus),
    ("idle_threshold_min", Category::History),
    ("activity_retention_days", Category::History),
    ("passive_apps", Category::History),
    ("private_apps", Category::History),
    ("journal_lock", Category::Journal),
    ("journal_pin_hash", Category::Journal),
    ("journal_setup", Category::Journal),
    ("note_font_size", Category::Notes),
    ("notes_list_hidden", Category::Notes),
    ("theme", Category::Appearance),
    ("sounds", Category::Appearance),
    ("sound_styles", Category::Appearance),
    ("sound_volume", Category::Appearance),
    ("dnd_on_seal", Category::Behavior),
    ("dnd_on_quiet", Category::Behavior),
    ("close_action", Category::Behavior),
    ("compact_on_focus", Category::Behavior),
    // Under no switch: one emergency unlock a day across all your PCs (2026-12-01; its uptime
    // stays local), one weekly email to the partner, and the switches themselves.
    ("emergency_used_at", Category::Always),
    ("partner_weekly_summary", Category::Always),
    ("partner_summary_sent_week", Category::Always),
    ("display_name", Category::Always),
    ("onboarded", Category::Always),
    ("sync_off_focus", Category::Always),
    ("sync_off_history", Category::Always),
    ("sync_off_notes", Category::Always),
    ("sync_off_journal", Category::Always),
    ("sync_off_goals", Category::Always),
    ("sync_off_appearance", Category::Always),
    ("sync_off_behavior", Category::Always),
    // Which Google account the links belong to (3.5d): a PC on another account never writes.
    ("gcal_links_account", Category::Always),
];

/// `settings` rows that sync: the keys in [`SYNCED_SETTINGS`]. Kept in step by a test.
const SETTINGS_ONLY: &str = "{r}.key IN ('daily_goal_min', 'daily_reset_time', 'rest_days_mask', 'week_target_min', 'weekly_recap', \
'recap_seen_week', 'checkin_on_startup', 'idle_threshold_min', 'activity_retention_days', 'passive_apps', 'private_apps', \
'partner_weekly_summary', 'partner_summary_sent_week', 'display_name', 'onboarded', 'home_layout', 'week_view', 'tomorrow_tab', \
'tomorrow_mark_before', 'distraction_suggestions_dismissed', 'quiet_hours', 'pause_mode', 'journal_lock', 'journal_pin_hash', \
'journal_setup', 'note_font_size', 'notes_list_hidden', 'theme', 'sounds', 'sound_styles', 'sound_volume', 'dnd_on_seal', \
'dnd_on_quiet', 'close_action', 'compact_on_focus', 'emergency_used_at', 'sync_off_focus', 'sync_off_history', 'sync_off_notes', 'sync_off_journal', 'sync_off_goals', 'sync_off_appearance', 'sync_off_behavior', 'gcal_links_account')";

pub fn class(table: &str) -> Option<Class> {
    TABLES.iter().find(|(t, _)| *t == table).map(|(_, c)| *c)
}

pub(crate) fn synced_table(table: &str) -> Option<Synced> {
    match class(table)? {
        Class::Sync(s) => Some(s),
        _ => None,
    }
}

/// This PC's id (the migration makes it; Start over and Restore carry it).
pub const K_DEVICE: &str = "device_id";

/// SQL for this PC's id, usable from any connection (the guard's too).
pub const THIS_DEVICE: &str = "(SELECT value FROM settings WHERE key = 'device_id')";

/// Moves this PC's clock on for a write made now, in SQL, as `live::tick` does (review A2): the
/// wall time, or the last clock's plus one on its counter when that is ahead.
fn tick_sql(cond: &str) -> String {
    format!(
        "UPDATE sync_control SET hlc = (SELECT printf('%013d.%05d.%s',            CASE WHEN x.n > x.lw THEN x.n WHEN x.lc >= 99999 THEN x.lw + 1 ELSE x.lw END,            CASE WHEN x.n > x.lw OR x.lc >= 99999 THEN 0 ELSE x.lc + 1 END,            COALESCE({THIS_DEVICE}, ''))          FROM (SELECT {NOW_MS} AS n, CAST(substr(hlc, 1, 13) AS INTEGER) AS lw, CAST(substr(hlc, 15, 5) AS INTEGER) AS lc                FROM sync_control WHERE id = 1) x) WHERE id = 1 AND {cond};"
    )
}

/// Records a change with the clock it was made at.
fn record_sql(table: &str, op: &str, key: &str, fields: &str, cond: &str) -> String {
    format!(
        "{}
INSERT INTO sync_changes (tbl, row_key, op, fields, at, hlc) SELECT '{table}', {key}, '{op}', {fields}, {NOW_MS},          (SELECT hlc FROM sync_control WHERE id = 1) WHERE {cond};",
        tick_sql(cond)
    )
}

/// Logs a row whole, as an insert made here now, even while applying another PC's changes:
/// a row this PC keeps against an older delete from another PC goes back to it (review A1).
pub(crate) fn relog_whole(conn: &Connection, table: &str, rowid: i64) -> rusqlite::Result<()> {
    let Some(s) = synced_table(table) else { return Ok(()) };
    if !s.triggers {
        return Ok(());
    }
    let cols = columns(conn, table, &s)?;
    let pairs: Vec<String> = cols.iter().map(|(c, b)| format!("'{c}', {}", field(&s, c, *b, "r"))).collect();
    let key = match s.key {
        Key::SyncId => "r.sync_id".to_string(),
        Key::Natural(_) => key_expr(table, "r", 0),
    };
    let on = "(SELECT enabled = 1 FROM sync_control WHERE id = 1)";
    conn.execute(&tick_sql(on), [])?;
    conn.execute(
        &format!(
            "INSERT INTO sync_changes (tbl, row_key, op, fields, at, hlc) SELECT '{table}', {key}, 'insert', json_object({}), {NOW_MS},              (SELECT hlc FROM sync_control WHERE id = 1) FROM {table} r WHERE r.rowid = ?1 AND {on}",
            pairs.join(", ")
        ),
        [rowid],
    )?;
    Ok(())
}

/// Records only while sync is on and the write isn't one being applied or pruned.
const RECORDING: &str = "(SELECT enabled = 1 AND applying = 0 FROM sync_control WHERE id = 1)";

const NOW_MS: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";

/// The key of `alias`'s row in `table`, as SQL text.
fn key_expr(table: &str, alias: &str, depth: usize) -> String {
    let s = synced_table(table).unwrap_or_else(|| panic!("{table} doesn't sync"));
    match s.key {
        Key::SyncId => format!("{alias}.sync_id"),
        Key::Natural(cols) => {
            let parts: Vec<String> = cols.iter().map(|c| value_expr(&s, c, alias, depth)).collect();
            format!("json_array({})", parts.join(", "))
        }
    }
}

/// A column's value as it's written to the log: references become the referenced row's key.
fn value_expr(s: &Synced, col: &str, alias: &str, depth: usize) -> String {
    let p = format!("p{depth}");
    match s.refs.iter().find(|(c, _)| *c == col).map(|(_, r)| *r) {
        Some(Ref::Row(parent)) => {
            format!("(SELECT {} FROM {parent} {p} WHERE {p}.id = {alias}.{col})", key_expr(parent, &p, depth + 1))
        }
        Some(Ref::Task) => format!(
            "(CASE {alias}.task_kind WHEN 'todo' THEN (SELECT sync_id FROM todos WHERE id = {alias}.task_id) \
             WHEN 'routine' THEN (SELECT sync_id FROM daily_goals WHERE id = {alias}.task_id) END)"
        ),
        // Invalid JSON is passed through untouched rather than failing the write it rides on.
        Some(Ref::JsonIds(parent)) => format!(
            "(CASE WHEN {alias}.{col} IS NOT NULL AND json_valid({alias}.{col}) THEN \
             (SELECT json_group_array({}) FROM (SELECT value FROM json_each({alias}.{col}) ORDER BY key) j \
             JOIN {parent} {p} ON {p}.id = j.value) ELSE {alias}.{col} END)",
            key_expr(parent, &p, depth + 1)
        ),
        None => format!("{alias}.{col}"),
    }
}

/// The columns that sync, in table order, with whether each is a BLOB (logged as hex).
pub(crate) fn columns(conn: &Connection, table: &str, s: &Synced) -> rusqlite::Result<Vec<(String, bool)>> {
    let mut stmt = conn.prepare(&format!("SELECT name, type FROM pragma_table_info('{table}') ORDER BY cid"))?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (name, ty) = row?;
        if matches!(name.as_str(), "id" | "sync_id" | "sync_rev") || s.skip.contains(&name.as_str()) {
            continue;
        }
        out.push((name, ty.eq_ignore_ascii_case("BLOB")));
    }
    Ok(out)
}

fn field(s: &Synced, col: &str, blob: bool, alias: &str) -> String {
    let v = value_expr(s, col, alias, 0);
    if blob {
        format!("hex({v})")
    } else {
        v
    }
}

fn only(s: &Synced, alias: &str) -> String {
    s.only.map_or_else(|| "1".to_string(), |w| format!("({})", w.replace("{r}", alias)))
}

fn revise_trigger(table: &str) -> String {
    format!("sync_{table}_revise")
}

fn trigger_names(table: &str) -> [String; 3] {
    ["insert", "update", "delete"].map(|op| format!("sync_{table}_{op}"))
}

/// The triggers for one table: fill its ids on insert, and record inserts, updates and deletes.
fn triggers_for(conn: &Connection, table: &str, s: &Synced) -> rusqlite::Result<Vec<String>> {
    let cols = columns(conn, table, s)?;
    let all = |alias: &str| {
        let pairs: Vec<String> = cols.iter().map(|(c, b)| format!("'{c}', {}", field(s, c, *b, alias))).collect();
        format!("json_object({})", pairs.join(", "))
    };
    let changed = {
        let picks: Vec<String> = cols
            .iter()
            .map(|(c, b)| format!("SELECT '{c}' AS k, {} AS v WHERE OLD.{c} IS NOT NEW.{c}", field(s, c, *b, "NEW")))
            .collect();
        format!("(SELECT json_group_object(k, v) FROM ({}))", picks.join(" UNION ALL "))
    };
    let [ins, upd, del] = trigger_names(table);
    let record = |op: &str, key: &str, fields: &str, cond: &str| record_sql(table, op, key, fields, &format!("{RECORDING} AND {cond}"));

    // Ids first, so the change recorded below already carries them.
    let mut fill = String::new();
    if matches!(s.key, Key::SyncId) {
        fill.push_str(&format!("UPDATE {table} SET sync_id = lower(hex(randomblob(16))) WHERE rowid = NEW.rowid AND NEW.sync_id IS NULL;\n"));
    }
    if s.device {
        fill.push_str(&format!("UPDATE {table} SET device_id = {THIS_DEVICE} WHERE rowid = NEW.rowid AND NEW.device_id IS NULL;\n"));
    }
    let mut out = Vec::new();
    if s.triggers || !fill.is_empty() {
        let mut body = fill;
        if s.triggers {
            // Read back, so a filled sync_id and device_id are in the record.
            let key = match s.key {
                Key::SyncId => format!("(SELECT sync_id FROM {table} WHERE rowid = NEW.rowid)"),
                Key::Natural(_) => key_expr(table, "NEW", 0),
            };
            let insert_fields = format!("(SELECT {} FROM {table} r WHERE r.rowid = NEW.rowid)", all("r"));
            body.push_str(&record("insert", &key, &insert_fields, &only(s, "NEW")));
        }
        out.push(format!("CREATE TRIGGER {ins} AFTER INSERT ON {table} BEGIN\n{body}\nEND"));
    }
    if !s.triggers {
        // Sent in batches: any edit here (a reclassify, the open row growing) marks the row to
        // go again. Rows written while applying another PC's changes stay as they arrive.
        let watched: Vec<&str> = cols.iter().map(|(c, _)| c.as_str()).filter(|c| *c != "device_id").collect();
        out.push(format!(
            "CREATE TRIGGER {} AFTER UPDATE OF {} ON {table} WHEN (SELECT applying = 0 FROM sync_control WHERE id = 1) BEGIN\n\
             UPDATE {table} SET sync_rev = sync_rev + 1 WHERE rowid = NEW.rowid;\nEND",
            revise_trigger(table),
            watched.join(", ")
        ));
        return Ok(out);
    }

    // `device_id` is set once, on insert (its fill must not read as an edit).
    let watched: Vec<&str> = cols.iter().map(|(c, _)| c.as_str()).filter(|c| *c != "device_id").collect();
    let (old_key, new_key) = (key_expr(table, "OLD", 0), key_expr(table, "NEW", 0));
    let (was, is) = (only(s, "OLD"), only(s, "NEW"));
    let same_key = format!("({old_key}) IS ({new_key})");
    let upd_body = [
        // Still in, same key: the changed fields.
        record("update", &new_key, &changed, &format!("{was} AND {is} AND {same_key} AND {changed} <> '{{}}'")),
        // Left (an ended session can't, a user rule turned catalog can) or moved to a new key.
        record("delete", &old_key, "NULL", &format!("{was} AND (NOT {is} OR NOT {same_key})")),
        // Came in (a session that just ended) or arrived at a new key: sent whole.
        record("insert", &new_key, &all("NEW"), &format!("{is} AND (NOT {was} OR NOT {same_key})")),
    ]
    .join("\n");
    out.push(format!("CREATE TRIGGER {upd} AFTER UPDATE OF {} ON {table} BEGIN\n{upd_body}\nEND", watched.join(", ")));
    out.push(format!(
        "CREATE TRIGGER {del} AFTER DELETE ON {table} BEGIN\n{}\nEND",
        record("delete", &old_key, "NULL", &was)
    ));
    Ok(out)
}

/// (Re)creates every sync trigger from [`TABLES`]. Runs at every open, after migrations, so a
/// migration that rebuilds a table gets its triggers back with its current columns.
pub fn install(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let existing: Vec<String> = {
        let mut stmt = tx.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'sync\\_%' ESCAPE '\\'")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for name in existing {
        tx.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{name}\""))?;
    }
    // Nothing is applying while the database opens: a crash inside `unrecorded` mustn't leave
    // recording off for good (review A4).
    tx.execute("UPDATE sync_control SET applying = 0 WHERE id = 1", [])?;
    for (table, class) in TABLES {
        if let Class::Sync(s) = class {
            for sql in triggers_for(&tx, table, s)? {
                tx.execute_batch(&sql)?;
            }
        }
    }
    tx.commit()
}

/// A closed row of a batched table (activity, idle periods) that hasn't gone yet, whole, as an
/// upsert by its `sync_id`. `rev` goes back to [`mark_sent`] once the batch is stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsent {
    pub id: i64,
    pub rev: i64,
    pub change: Change,
}

/// Up to `limit` rows of `table` waiting to go, oldest first. `open` is the tracker's open activity
/// row, which grows every reading and goes once it closes. Rows from another PC go too, but only
/// after an edit here (a reclassify).
pub fn unsent(conn: &Connection, table: &str, open: Option<i64>, limit: usize) -> rusqlite::Result<Vec<Unsent>> {
    let Some(s) = synced_table(table).filter(|s| !s.triggers) else {
        return Ok(Vec::new());
    };
    let cols = columns(conn, table, &s)?;
    let pairs: Vec<String> = cols.iter().map(|(c, b)| format!("'{c}', {}", field(&s, c, *b, "r"))).collect();
    let sql = format!(
        "SELECT r.id, r.sync_rev, r.sync_id, json_object({}) FROM {table} r
         WHERE r.sync_rev > 0 AND r.id IS NOT ?1 AND {} ORDER BY r.id LIMIT ?2",
        pairs.join(", "),
        only(&s, "r")
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![open, limit as i64], |r| {
        Ok(Unsent {
            id: r.get(0)?,
            rev: r.get(1)?,
            change: Change { tbl: table.to_string(), row_key: r.get(2)?, op: "insert".into(), fields: r.get(3)? },
        })
    })?;
    rows.collect()
}

/// Marks a stored batch as sent. A row edited since it was read keeps its place in the next one.
pub fn mark_sent(conn: &Connection, table: &str, sent: &[Unsent]) -> rusqlite::Result<()> {
    if synced_table(table).filter(|s| !s.triggers).is_none() {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare(&format!("UPDATE {table} SET sync_rev = 0 WHERE id = ?1 AND sync_rev = ?2"))?;
        for u in sent {
            stmt.execute(rusqlite::params![u.id, u.rev])?;
        }
    }
    tx.commit()
}

/// One change to a synced row, as recorded here or arriving from another PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub tbl: String,
    pub row_key: Option<String>,
    pub op: String,
    pub fields: Option<String>,
}

/// What a change from another PC would loosen here, so it waits (SPEC 6: settings that loosen
/// blocking are locked during sessions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Loosens a seal: waits while this PC is sealed.
    Seal,
    /// Loosens the Distractions list, which seals and quiet windows both block: waits while
    /// either is on.
    Blocking,
    /// Changes the quiet schedule, which holds for the whole window (`quiet_save`).
    Quiet,
}

impl Hold {
    fn as_str(self) -> &'static str {
        match self {
            Hold::Seal => "seal",
            Hold::Blocking => "blocking",
            Hold::Quiet => "quiet",
        }
    }
    fn holds(self, sealed: bool, quiet_on: bool) -> bool {
        match self {
            Hold::Seal => sealed,
            Hold::Blocking => sealed || quiet_on,
            Hold::Quiet => quiet_on,
        }
    }
}

/// Whether a change from another PC would loosen blocking here. Tightening (a new distraction,
/// a new rule, an emergency unlock used elsewhere) never waits.
pub fn loosens(c: &Change) -> Option<Hold> {
    let setting = || {
        c.row_key
            .as_deref()
            .and_then(|k| serde_json::from_str::<Vec<String>>(k).ok())
            .and_then(|k| k.into_iter().next())
    };
    match (c.tbl.as_str(), c.op.as_str()) {
        ("distractions", "delete") | ("distraction_allows", "insert") => Some(Hold::Blocking),
        ("profile_rules", "delete") | ("profiles", "delete") => Some(Hold::Seal),
        ("settings", _) if setting().as_deref() == Some("quiet_hours") => Some(Hold::Quiet),
        _ => None,
    }
}

/// Lets a change from another PC through now, or holds it. Anything after a held change to the
/// same row waits behind it, so the row's changes still land in order.
pub fn gate(conn: &Connection, c: &Change, hlc: &str, sealed: bool, quiet_on: bool, now: i64) -> rusqlite::Result<bool> {
    // A batch is read again until it settles (live.rs). A change already waiting here stays
    // one entry, not one per read (sandbox test 3.8, 2026-12-03).
    let waiting: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sync_held WHERE tbl = ?1 AND row_key IS ?2 AND op = ?3 AND hlc IS ?4 AND fields IS ?5)",
        rusqlite::params![c.tbl, c.row_key, c.op, hlc, c.fields],
        |r| r.get(0),
    )?;
    if waiting {
        return Ok(false);
    }
    let behind: Option<String> = conn
        .query_row(
            "SELECT until FROM sync_held WHERE tbl = ?1 AND row_key IS ?2 ORDER BY seq LIMIT 1",
            rusqlite::params![c.tbl, c.row_key],
            |r| r.get(0),
        )
        .optional()?;
    let until = match behind {
        Some(until) => until,
        None => match loosens(c).filter(|h| h.holds(sealed, quiet_on)) {
            Some(h) => h.as_str().to_string(),
            None => return Ok(true),
        },
    };
    conn.execute(
        "INSERT INTO sync_held (tbl, row_key, op, fields, until, at, hlc) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![c.tbl, c.row_key, c.op, c.fields, until, now, hlc],
    )?;
    Ok(false)
}

/// The held changes that can land now, in the order they arrived, taken off the queue. Called
/// when a seal ends and when a quiet window ends (wired up with live sync, phase 3).
/// Each with the clock it arrived with.
pub fn release(conn: &Connection, sealed: bool, quiet_on: bool) -> rusqlite::Result<Vec<(Change, String)>> {
    let free: Vec<String> = [Hold::Seal, Hold::Blocking, Hold::Quiet]
        .into_iter()
        .filter(|h| !h.holds(sealed, quiet_on))
        .map(|h| format!("'{}'", h.as_str()))
        .collect();
    if free.is_empty() {
        return Ok(Vec::new());
    }
    // A savepoint, so this also works inside a caller's transaction (live.rs release_held).
    conn.execute_batch("SAVEPOINT sync_release")?;
    let taken = (|| -> rusqlite::Result<Vec<(i64, (Change, String))>> {
        let sql = format!("SELECT seq, tbl, row_key, op, fields, hlc FROM sync_held WHERE until IN ({}) ORDER BY seq", free.join(", "));
        let out: Vec<(i64, (Change, String))> = {
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get(0)?, (Change { tbl: r.get(1)?, row_key: r.get(2)?, op: r.get(3)?, fields: r.get(4)? }, r.get(5)?)))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (seq, _) in &out {
            conn.execute("DELETE FROM sync_held WHERE seq = ?1", [seq])?;
        }
        Ok(out)
    })();
    let out = match taken {
        Ok(out) => {
            conn.execute_batch("RELEASE sync_release")?;
            out
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO sync_release; RELEASE sync_release");
            return Err(e);
        }
    };
    Ok(out.into_iter().map(|(_, c)| c).collect())
}

/// After Start over or Restore: rows the restored data marked as its own PC (`was`) are this
/// PC's now. Not a change to sync: they're this PC's history either way.
pub fn adopt_device(conn: &Connection, was: Option<&str>) -> rusqlite::Result<()> {
    let Some(was) = was else { return Ok(()) };
    unrecorded(conn, || {
        for t in ["sessions", "activity", "idle_periods"] {
            conn.execute(&format!("UPDATE {t} SET device_id = {THIS_DEVICE} WHERE device_id = ?1"), [was])?;
        }
        Ok(())
    })
}

/// Runs `f` with recording paused: this PC's own retention pruning, and (phase 3) changes
/// arriving from another PC. Recording resumes even if `f` fails.
pub fn unrecorded<T>(conn: &Connection, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    conn.execute("UPDATE sync_control SET applying = 1 WHERE id = 1", [])?;
    let out = f();
    conn.execute("UPDATE sync_control SET applying = 0 WHERE id = 1", [])?;
    out
}

#[cfg(test)]
pub fn set_recording(conn: &Connection, on: bool) {
    conn.execute("UPDATE sync_control SET enabled = ?1 WHERE id = 1", [on as i64]).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::prepare(&mut conn).unwrap();
        conn
    }

    fn changes(conn: &Connection) -> Vec<(String, Option<String>, String, Option<String>)> {
        let mut stmt = conn.prepare("SELECT tbl, row_key, op, fields FROM sync_changes ORDER BY seq").unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }

    fn json(s: &Option<String>) -> serde_json::Value {
        serde_json::from_str(s.as_deref().unwrap_or("null")).unwrap()
    }

    #[test]
    fn every_table_is_classified() {
        let conn = db();
        for t in crate::db::tables(&conn).unwrap() {
            assert!(class(&t).is_some(), "{t} isn't in sync::TABLES: decide whether it syncs");
        }
        for (t, _) in TABLES {
            assert!(crate::db::tables(&conn).unwrap().iter().any(|x| x == t), "{t} is in sync::TABLES but not the database");
        }
    }

    #[test]
    fn the_settings_filter_matches_the_list() {
        for (k, _) in SYNCED_SETTINGS {
            assert!(SETTINGS_ONLY.contains(&format!("'{k}'")), "{k} is missing from SETTINGS_ONLY");
        }
        assert_eq!(SETTINGS_ONLY.matches('\'').count() / 2, SYNCED_SETTINGS.len());
        for local in [K_DEVICE, "on_login", "guard_close_elevated", "gcal_sync_token", "partner_linked", "compact_offset", "emergency_used_uptime"] {
            assert!(!SYNCED_SETTINGS.iter().any(|(k, _)| *k == local), "{local} must stay on this PC");
        }
    }

    #[test]
    fn skipped_and_referenced_columns_exist() {
        let conn = db();
        for (t, c) in TABLES {
            let Class::Sync(s) = c else { continue };
            let cols: Vec<String> = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{t}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            let named = s.skip.iter().copied().chain(s.refs.iter().map(|(c, _)| *c)).chain(match s.key {
                Key::Natural(k) => k.to_vec(),
                Key::SyncId => vec!["sync_id"],
            });
            for col in named {
                assert!(cols.iter().any(|x| x == col), "{t}.{col} is named in sync::TABLES but doesn't exist");
            }
            if s.device {
                assert!(cols.iter().any(|x| x == "device_id"), "{t} needs a device_id column");
            }
        }
    }

    #[test]
    fn every_synced_table_has_its_triggers() {
        let conn = db();
        let names: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for (t, c) in TABLES {
            let Class::Sync(s) = c else { continue };
            let [i, u, d] = trigger_names(t);
            if s.triggers {
                for n in [&i, &u, &d] {
                    assert!(names.contains(n), "{n} is missing");
                }
            } else {
                assert!(!names.contains(&u) && !names.contains(&d), "{t} is sent in batches, not by triggers");
                assert!(names.contains(&revise_trigger(t)), "{t} marks edited rows to go again");
            }
        }
        // Installing again (every open) leaves the same set.
        install(&conn).unwrap();
        let again: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger'", [], |r| r.get(0)).unwrap();
        assert_eq!(again as usize, names.len());
    }

    #[test]
    fn nothing_is_recorded_until_sync_is_on() {
        let conn = db();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        conn.execute("UPDATE trackers SET name = 'Tea'", []).unwrap();
        conn.execute("DELETE FROM trackers", []).unwrap();
        assert!(changes(&conn).is_empty());
    }

    #[test]
    fn new_rows_get_a_sync_id_and_this_pcs_device() {
        let conn = db();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        let id: String = conn.query_row("SELECT sync_id FROM trackers", [], |r| r.get(0)).unwrap();
        assert_eq!(id.len(), 32);
        conn.execute("INSERT INTO sessions (profile_id, started_at, planned_minutes, outcome, source) VALUES (NULL, 1, 25, 'completed', 'manual')", []).unwrap();
        let (sid, dev): (String, String) = conn.query_row("SELECT sync_id, device_id FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let me: String = conn.query_row(&format!("SELECT {THIS_DEVICE}"), [], |r| r.get(0)).unwrap();
        assert_eq!((sid.len(), dev), (32, me));
        // A row arriving with its own ids keeps them.
        conn.execute("INSERT INTO sessions (profile_id, started_at, planned_minutes, outcome, source, sync_id, device_id) VALUES (NULL, 2, 25, 'completed', 'manual', 'abc', 'laptop')", []).unwrap();
        let kept: (String, String) = conn.query_row("SELECT sync_id, device_id FROM sessions WHERE started_at = 2", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(kept, ("abc".into(), "laptop".into()));
    }

    #[test]
    fn records_inserts_changed_fields_and_deletes() {
        let conn = db();
        set_recording(&conn, true);
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        let key: String = conn.query_row("SELECT sync_id FROM trackers", [], |r| r.get(0)).unwrap();
        conn.execute("UPDATE trackers SET name = 'Tea', unit = 'L'", []).unwrap();
        // A write that changes nothing records nothing.
        conn.execute("UPDATE trackers SET name = 'Tea'", []).unwrap();
        conn.execute("DELETE FROM trackers", []).unwrap();
        let c = changes(&conn);
        assert_eq!(c.len(), 3, "{c:?}");
        assert_eq!((c[0].0.as_str(), c[0].1.as_deref(), c[0].2.as_str()), ("trackers", Some(key.as_str()), "insert"));
        assert_eq!(json(&c[0].3)["name"], "Water");
        assert!(json(&c[0].3).get("id").is_none() && json(&c[0].3).get("sync_id").is_none());
        assert_eq!((c[1].2.as_str(), json(&c[1].3)), ("update", serde_json::json!({ "name": "Tea" })));
        assert_eq!((c[2].1.as_deref(), c[2].2.as_str(), c[2].3.as_deref()), (Some(key.as_str()), "delete", None));
    }

    #[test]
    fn references_are_recorded_as_the_other_rows_keys() {
        let conn = db();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1), ('Sleep', 'h', 'number', 'chart', 1, 1)", []).unwrap();
        let ids: Vec<(i64, String)> = conn.prepare("SELECT id, sync_id FROM trackers ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        set_recording(&conn, true);
        // The JSON list keeps its order, as keys.
        conn.execute("INSERT INTO checkins (name, time, days_mask, tracker_ids, include_goal_review, sort) VALUES ('Evening', '21:00', 127, ?1, 0, 0)", [format!("[{},{}]", ids[1].0, ids[0].0)]).unwrap();
        let c = changes(&conn);
        assert_eq!(json(&c[0].3)["tracker_ids"], serde_json::json!([ids[1].1, ids[0].1]));
        // A natural key carries its parent's key.
        conn.execute("INSERT INTO daily_goals (name, sort, active) VALUES ('Read', 0, 1)", []).unwrap();
        let (gid, gkey): (i64, String) = conn.query_row("SELECT id, sync_id FROM daily_goals", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        conn.execute("INSERT INTO daily_goal_checks (goal_id, date, done_at) VALUES (?1, '2026-12-01', 5)", [gid]).unwrap();
        let last = changes(&conn).pop().unwrap();
        assert_eq!(last.0, "daily_goal_checks");
        assert_eq!(json(&last.1), serde_json::json!([gkey, "2026-12-01"]));
        assert_eq!(json(&last.3)["goal_id"], serde_json::json!(gkey));
        // Invalid JSON in a list passes through instead of failing the write.
        conn.execute("UPDATE checkins SET tracker_ids = 'not json'", []).unwrap();
    }

    #[test]
    fn this_pcs_columns_never_record() {
        let conn = db();
        conn.execute("INSERT INTO todos (title, due_date, duration_min, updated_at, created_at) VALUES ('Essay', '2026-12-01', 30, 1, 1)", []).unwrap();
        conn.execute("INSERT INTO notes (title, body, pinned, created_at, updated_at) VALUES ('N', '', 0, 1, 1)", []).unwrap();
        set_recording(&conn, true);
        // Google links sync since the calendar lease (3.5d); the seal a thought was parked from doesn't.
        conn.execute("UPDATE todos SET parked_session = NULL", []).unwrap();
        conn.execute("UPDATE notes SET share_token = 't', share_key = 'k'", []).unwrap();
        conn.execute("INSERT INTO settings (key, value) VALUES ('compact_offset', '1,2'), ('gcal_sync_token', 'x')", []).unwrap();
        conn.execute("UPDATE settings SET value = 'z' WHERE key = 'device_id'", []).unwrap();
        assert!(changes(&conn).is_empty(), "{:?}", changes(&conn));
        // A synced setting records by its key.
        crate::db::set_setting(&conn, "theme", "dusk").unwrap();
        let c = changes(&conn);
        assert_eq!((c[0].0.as_str(), json(&c[0].1), json(&c[0].3)["value"].clone()), ("settings", serde_json::json!(["theme"]), serde_json::json!("dusk")));
    }

    #[test]
    fn a_session_is_sent_once_it_ends_and_its_heartbeat_never_is() {
        let conn = db();
        set_recording(&conn, true);
        conn.execute("INSERT INTO sessions (profile_id, started_at, planned_minutes, outcome, source) VALUES (NULL, 1, 25, NULL, 'manual')", []).unwrap();
        conn.execute("UPDATE sessions SET last_seen_at = 99, last_seen_uptime = 5", []).unwrap();
        conn.execute("UPDATE sessions SET attempts_blocked = attempts_blocked + 1", []).unwrap();
        assert!(changes(&conn).is_empty(), "an unfinished session is this PC's seal: {:?}", changes(&conn));
        conn.execute("UPDATE sessions SET ended_at = 1500001, outcome = 'completed'", []).unwrap();
        let c = changes(&conn);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].2, "insert");
        let f = json(&c[0].3);
        assert_eq!((f["outcome"].clone(), f["attempts_blocked"].clone()), (serde_json::json!("completed"), serde_json::json!(1)));
        assert!(f.get("last_seen_at").is_none() && f.get("device_id").is_some());
        // After that, a change to it is an update.
        conn.execute("UPDATE sessions SET focus_rating = 4", []).unwrap();
        assert_eq!(changes(&conn).pop().unwrap().2, "update");
    }

    #[test]
    fn a_natural_key_change_is_a_delete_and_an_insert() {
        let conn = db();
        conn.execute("INSERT INTO distractions (kind, value, label, created_at) VALUES ('site', 'youtube.com', 'YouTube', 1)", []).unwrap();
        set_recording(&conn, true);
        conn.execute("UPDATE distractions SET value = 'm.youtube.com'", []).unwrap();
        conn.execute("UPDATE distractions SET label = 'YT'", []).unwrap();
        let c = changes(&conn);
        let ops: Vec<(&str, serde_json::Value)> = c.iter().map(|x| (x.2.as_str(), json(&x.1))).collect();
        assert_eq!(
            ops,
            vec![
                ("delete", serde_json::json!(["site", "youtube.com"])),
                ("insert", serde_json::json!(["site", "m.youtube.com"])),
                ("update", serde_json::json!(["site", "m.youtube.com"])),
            ]
        );
    }

    #[test]
    fn catalog_rules_stay_local_and_user_rules_sync() {
        let conn = db();
        set_recording(&conn, true);
        conn.execute("INSERT INTO classification_rules (match_kind, pattern, category, source) VALUES ('exe', 'a.exe', 'neutral', 'catalog')", []).unwrap();
        assert!(changes(&conn).is_empty());
        conn.execute("UPDATE classification_rules SET source = 'user', category = 'productive' WHERE pattern = 'a.exe'", []).unwrap();
        assert_eq!(changes(&conn).pop().unwrap().2, "insert");
    }

    #[test]
    fn activity_is_never_recorded_by_triggers_but_gets_its_ids() {
        let conn = db();
        set_recording(&conn, true);
        conn.execute("INSERT INTO activity (ts, exe, title, duration_s, category) VALUES (1, 'code.exe', 'main.rs', 2, 'productive')", []).unwrap();
        conn.execute("UPDATE activity SET duration_s = duration_s + 2", []).unwrap();
        assert!(changes(&conn).is_empty());
        let (sid, dev): (Option<String>, Option<String>) = conn.query_row("SELECT sync_id, device_id FROM activity", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert!(sid.is_some() && dev.is_some());
    }

    #[test]
    fn closed_activity_goes_in_batches_and_edits_go_again() {
        let conn = db();
        conn.execute("INSERT INTO sessions (started_at, ended_at, planned_minutes, outcome, source) VALUES (0, 60000, 25, 'completed', 'manual')", []).unwrap();
        let sess: String = conn.query_row("SELECT sync_id FROM sessions", [], |r| r.get(0)).unwrap();
        let add = |ts: i64| {
            conn.execute("INSERT INTO activity (ts, exe, title, duration_s, category, session_id) VALUES (?1, 'code.exe', 'main.rs', 2, 'productive', 1)", [ts]).unwrap();
            conn.last_insert_rowid()
        };
        let (a, b, open) = (add(1), add(2), add(3));
        conn.execute("UPDATE activity SET duration_s = duration_s + 2 WHERE id = ?1", [open]).unwrap();
        conn.execute("INSERT INTO idle_periods (started_at, ended_at) VALUES (5, 9)", []).unwrap();
        conn.execute("INSERT INTO idle_periods (started_at) VALUES (10)", []).unwrap();

        // The open row and the idle stretch still going wait; the rest go whole, by sync_id.
        let batch = unsent(&conn, "activity", Some(open), 100).unwrap();
        assert_eq!(batch.iter().map(|u| u.id).collect::<Vec<_>>(), vec![a, b]);
        let f: serde_json::Value = serde_json::from_str(batch[0].change.fields.as_deref().unwrap()).unwrap();
        assert_eq!((f["title"].clone(), f["session_id"].clone()), (serde_json::json!("main.rs"), serde_json::json!(sess)));
        assert!(f.get("sync_rev").is_none() && f.get("id").is_none());
        assert_eq!(unsent(&conn, "idle_periods", None, 100).unwrap().len(), 1);
        assert_eq!(unsent(&conn, "activity", Some(open), 1).unwrap().len(), 1, "a batch has a limit");

        // Reclassified while the batch was on its way: b goes again, a doesn't.
        conn.execute("UPDATE activity SET category = 'neutral' WHERE id = ?1", [b]).unwrap();
        mark_sent(&conn, "activity", &batch).unwrap();
        let next = unsent(&conn, "activity", Some(open), 100).unwrap();
        assert_eq!(next.iter().map(|u| u.id).collect::<Vec<_>>(), vec![b]);
        mark_sent(&conn, "activity", &next).unwrap();
        // The open row closes (the tracker opens another): it goes in the next batch.
        assert_eq!(unsent(&conn, "activity", Some(add(4)), 100).unwrap().iter().map(|u| u.id).collect::<Vec<_>>(), vec![open]);
        // Rows from another PC arrive as sent, and pruning them isn't an edit.
        unrecorded(&conn, || conn.execute("INSERT INTO activity (ts, exe, title, duration_s, category, sync_id, device_id, sync_rev) VALUES (7, 'a.exe', 't', 2, 'neutral', 'x', 'laptop', 0)", [])).unwrap();
        unrecorded(&conn, || conn.execute("UPDATE activity SET duration_s = 4 WHERE sync_id = 'x'", [])).unwrap();
        assert!(unsent(&conn, "activity", None, 100).unwrap().iter().all(|u| u.change.row_key.as_deref() != Some("x")));
        assert!(unsent(&conn, "sessions", None, 100).unwrap().is_empty(), "sessions go by their triggers");
    }

    #[test]
    fn pruning_and_applied_changes_are_not_recorded() {
        let conn = db();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        set_recording(&conn, true);
        unrecorded(&conn, || conn.execute("DELETE FROM trackers", [])).unwrap();
        assert!(changes(&conn).is_empty());
        // Recording resumes, even after a failure inside.
        let _ = unrecorded(&conn, || conn.execute("INSERT INTO nowhere VALUES (1)", []));
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Tea', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        assert_eq!(changes(&conn).len(), 1);
    }

    #[test]
    fn another_connection_without_app_functions_can_still_write() {
        // The guard service opens the database on its own, with nothing registered.
        let dir = std::env::temp_dir().join(format!("sanctum-sync-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.db");
        let conn = crate::db::open(&path).unwrap();
        set_recording(&conn, true);
        let other = Connection::open(&path).unwrap();
        other.execute("INSERT INTO tamper_events (session_id, ts, kind) VALUES (NULL, 1, 'killed')", []).unwrap();
        other.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", params![]).unwrap();
        assert_eq!(changes(&conn).len(), 1);
        drop((conn, other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn open_session(conn: &Connection, device: Option<&str>, started: i64) {
        conn.execute(
            "INSERT INTO sessions (profile_id, profile_name, started_at, planned_minutes, last_seen_at, device_id) VALUES (NULL, 'Work', ?1, 60, ?1, ?2)",
            params![started, device],
        )
        .unwrap();
    }

    #[test]
    fn another_pcs_unfinished_session_is_never_resumed_or_held() {
        let conn = db();
        let now = 1_000_000_000;
        // Another PC's open session, newer than nothing here: never this PC's seal.
        open_session(&conn, Some("laptop"), now - 60_000);
        assert!(crate::guard::open_session(&conn).unwrap().is_none());
        let (active, _) = crate::session::resume_at(&conn, now, None).unwrap();
        assert!(active.is_none());
        let laptop: Option<i64> = conn.query_row("SELECT ended_at FROM sessions WHERE device_id = 'laptop'", [], |r| r.get(0)).unwrap();
        assert!(laptop.is_none(), "resuming here must not close the other PC's session");
        // This PC's own open session, even older, is the one resumed and held.
        open_session(&conn, None, now - 120_000);
        assert_eq!(crate::guard::open_session(&conn).unwrap().map(|s| s.started_at), Some(now - 120_000));
        let (active, _) = crate::session::resume_at(&conn, now, None).unwrap();
        assert!(active.is_some());
    }

    #[test]
    fn restore_keeps_this_pcs_id_and_adopts_the_backups_rows() {
        let old = db();
        let mine: String = old.query_row(&format!("SELECT {THIS_DEVICE}"), [], |r| r.get(0)).unwrap();
        let carried = crate::backup::carried_settings(&old);
        // A backup with its own id (another install, or from before sync existed).
        let restored = db();
        let theirs: String = restored.query_row(&format!("SELECT {THIS_DEVICE}"), [], |r| r.get(0)).unwrap();
        open_session(&restored, None, 5);
        open_session(&restored, Some("laptop"), 6);
        set_recording(&restored, true);
        crate::backup::restore_carried(&restored, &carried).unwrap();
        assert_ne!(mine, theirs);
        let now: String = restored.query_row(&format!("SELECT {THIS_DEVICE}"), [], |r| r.get(0)).unwrap();
        assert_eq!(now, mine);
        let devices: Vec<String> = restored.prepare("SELECT device_id FROM sessions ORDER BY started_at").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(devices, vec![mine, "laptop".to_string()]);
        assert!(changes(&restored).is_empty(), "adopting rows isn't a change to send");
    }

    /// Migrates a copy of a real database: `SANCTUM_DB_COPY=<path> cargo test real_copy -- --ignored`.
    #[test]
    #[ignore]
    fn real_copy_migrates_and_records() {
        let path = std::env::var("SANCTUM_DB_COPY").expect("SANCTUM_DB_COPY");
        let conn = crate::db::open(std::path::Path::new(&path)).unwrap();
        for t in ["profiles", "daily_goals", "todos", "trackers", "notes", "sessions", "activity"] {
            let missing: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {t} WHERE sync_id IS NULL"), [], |r| r.get(0)).unwrap();
            let total: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0)).unwrap();
            println!("{t}: {total} rows, {missing} without a sync id");
            assert_eq!(missing, 0);
        }
        set_recording(&conn, true);
        conn.execute("UPDATE todos SET title = title || '' WHERE id = (SELECT MIN(id) FROM todos)", []).unwrap();
        conn.execute("UPDATE daily_goals SET sort = sort + 1", []).unwrap();
        conn.execute("UPDATE notes SET updated_at = updated_at + 1", []).unwrap();
        conn.execute("UPDATE checkins SET sort = sort + 1", []).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM sync_changes", [], |r| r.get(0)).unwrap();
        let bad: i64 = conn.query_row("SELECT COUNT(*) FROM sync_changes WHERE row_key IS NULL OR NOT json_valid(fields)", [], |r| r.get(0)).unwrap();
        println!("{n} changes recorded, {bad} malformed");
        assert_eq!(bad, 0);
    }

    fn change(tbl: &str, key: serde_json::Value, op: &str) -> Change {
        Change { tbl: tbl.into(), row_key: Some(key.to_string()), op: op.into(), fields: None }
    }

    #[test]
    fn only_loosening_changes_are_held() {
        use serde_json::json;
        let site = json!(["site", "youtube.com"]);
        let allow = json!([["site", "youtube.com"], "/music"]);
        let rule = json!(["p1", "app", "discord.exe"]);
        assert_eq!(loosens(&change("distractions", site.clone(), "delete")), Some(Hold::Blocking));
        assert_eq!(loosens(&change("distractions", site.clone(), "insert")), None, "a new distraction tightens");
        assert_eq!(loosens(&change("distractions", site, "update")), None, "a label");
        assert_eq!(loosens(&change("distraction_allows", allow.clone(), "insert")), Some(Hold::Blocking));
        assert_eq!(loosens(&change("distraction_allows", allow, "delete")), None);
        assert_eq!(loosens(&change("profile_rules", rule.clone(), "delete")), Some(Hold::Seal));
        assert_eq!(loosens(&change("profile_rules", rule, "insert")), None);
        assert_eq!(loosens(&change("profiles", json!("p1"), "delete")), Some(Hold::Seal));
        assert_eq!(loosens(&change("settings", json!(["quiet_hours"]), "update")), Some(Hold::Quiet));
        assert_eq!(loosens(&change("settings", json!(["emergency_used_at"]), "update")), None, "using it elsewhere tightens");
        assert_eq!(loosens(&change("settings", json!(["theme"]), "update")), None);
        assert_eq!(loosens(&change("todos", json!("t1"), "delete")), None);
    }

    #[test]
    fn held_changes_wait_for_their_lock_and_keep_their_order() {
        use serde_json::json;
        let conn = db();
        let gone = change("distractions", json!(["site", "youtube.com"]), "delete");
        let back = change("distractions", json!(["site", "youtube.com"]), "insert");
        let rule = change("profile_rules", json!(["p1", "app", "discord.exe"]), "delete");
        let quiet = change("settings", json!(["quiet_hours"]), "update");
        // Nothing locked: everything lands.
        assert!(gate(&conn, &gone, "h", false, false, 1).unwrap());
        // Sealed: the removals wait; a later re-add of the same distraction waits behind its removal.
        assert!(!gate(&conn, &gone, "h", true, false, 2).unwrap());
        assert!(!gate(&conn, &back, "h", true, false, 3).unwrap(), "behind a held change to the same row");
        assert!(!gate(&conn, &rule, "h", true, false, 4).unwrap());
        assert!(gate(&conn, &quiet, "h", true, false, 5).unwrap(), "a seal doesn't lock the quiet schedule");
        assert!(gate(&conn, &change("distractions", json!(["site", "x.com"]), "insert"), "h", true, false, 6).unwrap());
        // Still sealed: nothing is released.
        assert!(release(&conn, true, false).unwrap().is_empty());
        // The seal ends during a quiet window: the rule lands, the Distractions list still waits.
        assert_eq!(release(&conn, false, true).unwrap().into_iter().map(|(c, _)| c).collect::<Vec<_>>(), vec![rule]);
        // The quiet window ends: the removal, then the re-add, in order.
        assert_eq!(release(&conn, false, false).unwrap().into_iter().map(|(c, _)| c).collect::<Vec<_>>(), vec![gone, back]);
        assert!(release(&conn, false, false).unwrap().is_empty());
        // Mid quiet window, the schedule waits like quiet_save does.
        assert!(!gate(&conn, &quiet, "h", false, true, 7).unwrap());
        assert_eq!(release(&conn, false, false).unwrap().into_iter().map(|(c, _)| c).collect::<Vec<_>>(), vec![quiet]);
    }

    #[test]
    fn a_held_change_read_again_stays_one_entry() {
        use serde_json::json;
        let conn = db();
        let gone = change("distractions", json!(["site", "youtube.com"]), "delete");
        // A batch is read again until it settles: the same change, the same clock.
        assert!(!gate(&conn, &gone, "h", true, false, 1).unwrap());
        assert!(!gate(&conn, &gone, "h", true, false, 2).unwrap());
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM sync_held", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(release(&conn, false, false).unwrap().len(), 1);
    }

    #[test]
    fn existing_rows_get_ids_from_the_migration() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_until(&mut conn, 30).unwrap();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        conn.execute("INSERT INTO sessions (profile_id, started_at, planned_minutes, outcome, source) VALUES (NULL, 1, 25, NULL, 'manual')", []).unwrap();
        crate::db::prepare(&mut conn).unwrap();
        let t: Option<String> = conn.query_row("SELECT sync_id FROM trackers", [], |r| r.get(0)).unwrap();
        let (s, d): (Option<String>, Option<String>) = conn.query_row("SELECT sync_id, device_id FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let me: String = conn.query_row(&format!("SELECT {THIS_DEVICE}"), [], |r| r.get(0)).unwrap();
        assert!(t.is_some() && s.is_some());
        assert_eq!(d, Some(me));
    }

    #[test]
    fn recording_comes_back_after_a_crash_while_applying() {
        let mut conn = db();
        set_recording(&conn, true);
        // As a crash inside unrecorded leaves it.
        conn.execute("UPDATE sync_control SET applying = 1 WHERE id = 1", []).unwrap();
        crate::db::prepare(&mut conn).unwrap();
        conn.execute("INSERT INTO trackers (name, unit, kind, display, sort, created_at) VALUES ('Water', 'L', 'number', 'chart', 0, 1)", []).unwrap();
        assert_eq!(changes(&conn).len(), 1, "the edit is recorded");
    }

    #[test]
    fn history_is_off_whenever_focus_is() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::prepare(&mut conn).unwrap();
        assert!(off(&conn).unwrap().is_empty());
        conn.execute("INSERT INTO settings (key, value) VALUES ('sync_off_focus', '1'), ('sync_off_nonsense', '1')", []).unwrap();
        assert_eq!(off(&conn).unwrap(), vec![Category::Focus, Category::History]);
        conn.execute("UPDATE settings SET value = '0' WHERE key = 'sync_off_focus'", []).unwrap();
        conn.execute("INSERT INTO settings (key, value) VALUES ('sync_off_history', '1')", []).unwrap();
        assert_eq!(off(&conn).unwrap(), vec![Category::History]);
    }

    #[test]
    fn the_old_switch_list_becomes_one_setting_per_switch() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_until(&mut conn, 35).unwrap();
        conn.execute("INSERT INTO settings (key, value) VALUES ('sync_off', '[\"notes\", \"journal\"]')", []).unwrap();
        crate::db::prepare(&mut conn).unwrap();
        assert_eq!(off(&conn).unwrap(), vec![Category::Notes, Category::Journal]);
        let old: i64 = conn.query_row("SELECT COUNT(*) FROM settings WHERE key = 'sync_off'", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 0);
    }

    /// No synced row links to a row whose category can be off while its own is on (the grouping
    /// decided 2026-12-02): otherwise it would wait for a parent that never comes.
    #[test]
    fn no_category_links_to_one_that_can_be_off_without_it() {
        let covers = |parent: Category, child: Category| parent == child || parent == Category::Always || (parent == Category::Focus && child == Category::History);
        for (t, c) in TABLES {
            let Class::Sync(s) = c else { continue };
            for (col, r) in s.refs {
                let parents: Vec<&str> = match r {
                    Ref::Row(p) | Ref::JsonIds(p) => vec![*p],
                    Ref::Task => vec!["todos", "daily_goals"],
                };
                for p in parents {
                    let pc = synced_table(p).unwrap().category;
                    assert!(covers(pc, s.category), "{t}.{col} links to {p}, which can be off while {t} syncs");
                }
            }
        }
    }
}
