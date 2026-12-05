//! Notes and journal pages from other devices: their images, and keeping both versions when
//! two devices edited the same page.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

/// Pages: text that two devices can both change, kept side by side instead of overwritten.
pub(super) const PAGES: &[&str] = &["notes", "journal_days"];
pub(super) const CONTENT: &[&str] = &["doc", "body"];
/// Carried in a page edit's fields: the clock of the version it was edited from.
pub(super) const BASE: &str = "~base";
const IMG: &str = "noteimg:";
const IMG_SHA: &str = "noteimg:sha:";
/// An image the sending device no longer had.
const IMG_GONE: &str = "noteimg:gone";

/// The clock of the page's text here, if it changed since sync began.
pub(super) fn version(conn: &Connection, tbl: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT MAX(hlc) FROM sync_meta WHERE tbl = ?1 AND row_key = ?2 AND field IN ('doc', 'body')",
        params![tbl, key],
        |r| r.get(0),
    )
}

/// Each `"noteimg:<ref>"` in a document, through `swap`. None when `swap` finds a reference it
/// can't resolve yet.
fn swap_images(doc: &str, mut swap: impl FnMut(&str) -> rusqlite::Result<Option<String>>) -> rusqlite::Result<Option<String>> {
    let pat = "\"noteimg:";
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    while let Some(i) = rest.find(pat) {
        out.push_str(&rest[..=i]);
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else {
            out.push_str(&rest[i + 1..]);
            return Ok(Some(out));
        };
        match swap(&after[..end])? {
            Some(r) => out.push_str(&r),
            None => return Ok(None),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    Ok(Some(out))
}

/// Image ids are this device's own: the document goes out naming each image by its sha.
pub(super) fn images_out(conn: &Connection, doc: &str) -> rusqlite::Result<String> {
    let out = swap_images(doc, |r| {
        let Ok(id) = r.parse::<i64>() else { return Ok(Some(format!("{IMG}{r}"))) };
        let sha: Option<String> = conn.query_row("SELECT sha FROM note_images WHERE id = ?1", [id], |x| x.get(0)).optional()?;
        Ok(Some(sha.map_or_else(|| IMG_GONE.to_string(), |sha| format!("{IMG_SHA}{sha}"))))
    })?;
    Ok(out.unwrap_or_else(|| doc.to_string()))
}

/// A document from another device, its images named by this device's ids. None while one hasn't arrived.
pub(super) fn images_in(conn: &Connection, doc: &str) -> rusqlite::Result<Option<String>> {
    swap_images(doc, |r| {
        let Some(sha) = r.strip_prefix("sha:") else {
            // A bare id is another device's, and means nothing here.
            return Ok(Some(IMG_GONE.to_string()));
        };
        let id: Option<i64> = conn.query_row("SELECT id FROM note_images WHERE sha = ?1", [sha], |x| x.get(0)).optional()?;
        Ok(id.map(|id| format!("{IMG}{id}")))
    })
}

/// A page's text as it is here.
pub(super) struct Page {
    title: String,
    body: String,
    doc: Option<String>,
}

pub(super) fn page(conn: &Connection, tbl: &str, id: i64) -> rusqlite::Result<Page> {
    let title = if tbl == "notes" { "title" } else { "''" };
    conn.query_row(&format!("SELECT {title}, body, doc FROM {tbl} WHERE rowid = ?1"), [id], |r| {
        Ok(Page { title: r.get(0)?, body: r.get(1)?, doc: r.get(2)? })
    })
}

/// The note as the window titles it: its title, else its first line, else "Untitled".
fn shown_title(p: &Page) -> String {
    let t = p.title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let first = p.body.trim().lines().next().unwrap_or("");
    let first = first.trim_start_matches("- ").trim_start_matches("[ ] ").trim_start_matches("[x] ").trim_start_matches('#').trim();
    if first.is_empty() {
        "Untitled".into()
    } else {
        first.chars().take(60).collect()
    }
}

/// A document's blocks, or the plain text as paragraphs when there's no document.
fn blocks(p: &Page) -> Vec<Value> {
    if let Some(Value::Object(d)) = p.doc.as_deref().and_then(|d| serde_json::from_str(d).ok()) {
        if let Some(Value::Array(c)) = d.get("content") {
            return c.clone();
        }
    }
    p.body
        .lines()
        .map(|l| {
            if l.is_empty() {
                serde_json::json!({ "type": "paragraph" })
            } else {
                serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": l }] })
            }
        })
        .collect()
}

/// Keeps this device's losing version: a note becomes its own note, "<title> (from <device>)"; a journal
/// day holds one page, so the version goes under a divider, "From <device>". Either is an edit made
/// here, sent to the other devices like any other.
pub(super) fn keep_both(conn: &Connection, tbl: &str, id: i64, mine: Page) -> rusqlite::Result<()> {
    let name = crate::devices::this_pc(conn).1;
    let now = crate::session::now_ms();
    record_here(conn, || {
        if tbl == "notes" {
            conn.execute(
                "INSERT INTO notes (title, body, doc, pinned, created_at, updated_at) VALUES (?1, ?2, ?3, 0, ?4, ?4)",
                params![format!("{} (from {name})", shown_title(&mine)), mine.body, mine.doc, now],
            )?;
        } else {
            let theirs = page(conn, tbl, id)?;
            let divider = format!("From {name}");
            let mut content = blocks(&theirs);
            content.push(serde_json::json!({ "type": "horizontalRule" }));
            content.push(serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": divider }] }));
            content.extend(blocks(&mine));
            let doc = serde_json::json!({ "type": "doc", "content": content }).to_string();
            let body = format!("{}\n\n{divider}\n\n{}", theirs.body.trim_end(), mine.body.trim_start());
            conn.execute(&format!("UPDATE {tbl} SET doc = ?1, body = ?2, updated_at = ?3 WHERE rowid = ?4"), params![doc, body, now, id])?;
        }
        Ok(())
    })
}

/// Inside `apply`, which records nothing: what `f` writes is recorded as this device's own edit.
fn record_here<T>(conn: &Connection, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    conn.execute("UPDATE sync_control SET applying = 0 WHERE id = 1", [])?;
    let out = f();
    conn.execute("UPDATE sync_control SET applying = 1 WHERE id = 1", [])?;
    out
}
