//! Pairing's server on Supabase: the `sync_*` tables (supabase/migrations/20261201120000_sync_pairing.sql)
//! through PostgREST, and the private `sync-snapshots` bucket through Storage, all as the
//! signed-in user, so row-level security decides what this device can reach. Binary values travel
//! as lowercase hex.

use crate::cmd::Text;
use crate::cloud::{self, URL};
use crate::live::{OpRow, Ops};
use crate::pairing::{PairingRow, Server, SnapshotRef, VaultRow};
use crate::vault::{hex, unhex};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::time::Duration;

const BUCKET: &str = "sync-snapshots";
const OFFLINE: &str = "Can't reach Sanctum's server.";

pub struct Supabase {
    http: Client,
    /// Snapshot chunks are up to 8 MB: a longer wait than the 20 s for small calls.
    files: Client,
    access: String,
    user: String,
}

/// A device row, for Setup › Devices.
#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub last_seen_at: String,
    /// Removing a device now would leave this one without the new key: it hasn't published its own
    /// under the current one (keys.rs). Filled in by devices.rs.
    #[serde(default)]
    pub needs_code: bool,
}

/// The sign-in session this request runs under, from the access token's `session_id` claim.
/// Each device records it on its device row, so removing the device can end exactly that session.
fn session_of(access: &str) -> Option<String> {
    use base64::Engine;
    let payload = access.split('.').nth(1)?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    let id = v["session_id"].as_str()?;
    (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then(|| id.to_string())
}

fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn ms(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.timestamp_millis())
}

fn bytes(v: &Value) -> Option<Vec<u8>> {
    unhex(v.as_str()?)
}

fn pairing_row(v: &Value) -> Option<PairingRow> {
    Some(PairingRow {
        id: v["id"].as_str()?.to_string(),
        spake_a: bytes(&v["spake_a"])?,
        spake_b: bytes(&v["spake_b"]),
        joining_name: v["joining_name"].as_str().map(String::from),
        wrapped: bytes(&v["wrapped"]),
        expires_at: ms(&v["expires_at"])?,
        used_at: ms(&v["used_at"]),
    })
}

impl Supabase {
    /// Signed in as the current user, or the sign-in error.
    pub fn connect(state: &cloud::State) -> Result<Self, String> {
        if !cloud::configured() {
            return Err("Accounts are off in this build.".into());
        }
        let (access, user) = cloud::session(state)?;
        let files = Client::builder().timeout(Duration::from_secs(300)).build().text()?;
        Ok(Supabase { http: state.http.clone(), files, access, user })
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        cloud::with_key(req).bearer_auth(&self.access)
    }

    fn rest(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        self.auth(self.http.request(method, format!("{URL}/rest/v1/{path}")))
    }

    /// Sends a write and returns the rows it touched (`return=representation`).
    fn write(&self, req: RequestBuilder) -> Result<Vec<Value>, String> {
        let v = cloud::send(req.header("Prefer", "return=representation"))?;
        Ok(v.as_array().cloned().unwrap_or_default())
    }

    fn object(&self, path: &str) -> String {
        format!("{URL}/storage/v1/object/{BUCKET}/{}/{path}", self.user)
    }

    /// Adds or renames this device on the account's device list, and marks it seen.
    pub fn register_device(&self, id: &str, name: &str) -> Result<(), String> {
        self.write(
            self.rest(reqwest::Method::POST, "sync_devices?on_conflict=user_id,id")
                .header("Prefer", "resolution=merge-duplicates")
                // Joining again clears a removal.
                .json(&json!({ "id": id, "name": name, "last_seen_at": iso(chrono::Utc::now().timestamp_millis()), "session_id": session_of(&self.access), "revoked_at": null })),
        )
        .map(|_| ())
    }

    /// A read with the server's clock from its reply.
    fn dated(&self, req: RequestBuilder) -> Result<(Value, i64), String> {
        let res = req.send().map_err(|_| OFFLINE.to_string())?;
        if !res.status().is_success() {
            return Err(cloud::error_text(res));
        }
        let now = server_time(&res).ok_or("Sanctum's server didn't say what time it is.")?;
        let v: Value = res.json().map_err(|_| OFFLINE.to_string())?;
        Ok((v, now))
    }

    /// Writes this device's live note, or clears it with None (sync_live_set).
    pub fn live_set(&self, device: &str, sealed: Option<&[u8]>) -> Result<(), String> {
        let device = device_filter(device)?;
        cloud::send(self.rest(reqwest::Method::POST, "rpc/sync_live_set").json(&json!({ "device": device, "live": sealed.map(hex) }))).map(|_| ())
    }

    pub fn devices(&self) -> Result<Vec<Device>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, "sync_devices?select=id,name,created_at,last_seen_at&revoked_at=is.null&order=created_at"))?;
        Ok(v.as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|r| {
                        Some(Device {
                            id: r["id"].as_str()?.into(),
                            name: r["name"].as_str()?.into(),
                            created_at: r["created_at"].as_str().unwrap_or("").into(),
                            last_seen_at: r["last_seen_at"].as_str().unwrap_or("").into(),
                            needs_code: false,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
}

impl Server for Supabase {
    fn user_id(&self) -> &str {
        &self.user
    }

    fn vault(&self) -> Result<Option<VaultRow>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, "sync_vaults?select=epoch,recovery_wrapped,recovery_snapshot,recovery_at,recovery_public"))?;
        let Some(r) = v.get(0) else { return Ok(None) };
        Ok(Some(VaultRow {
            epoch: r["epoch"].as_i64().unwrap_or(1),
            recovery_wrapped: bytes(&r["recovery_wrapped"]).ok_or("The vault on the server is damaged.")?,
            recovery_snapshot: serde_json::from_value::<SnapshotRef>(r["recovery_snapshot"].clone()).ok(),
            recovery_at: ms(&r["recovery_at"]),
            recovery_public: bytes(&r["recovery_public"]),
        }))
    }

    fn create_vault(&self, row: &VaultRow) -> Result<(), String> {
        self.write(
            self.rest(reqwest::Method::POST, "sync_vaults")
                .json(&json!({ "recovery_wrapped": hex(&row.recovery_wrapped), "recovery_public": row.recovery_public.as_deref().map(hex) })),
        )
        .map(|_| ())
    }

    fn set_recovery_snapshot(&self, snap: &SnapshotRef, expected: Option<&str>, _at: i64) -> Result<bool, String> {
        // Only while the pointer is still the one this device read; recovery_at is the server's
        // clock (sync_vaults_lock).
        let current = match expected {
            Some(id) if id.bytes().all(|b| b.is_ascii_hexdigit()) => format!("recovery_snapshot->>id=eq.{id}"),
            Some(_) => return Ok(false),
            None => "recovery_snapshot=is.null".to_string(),
        };
        let rows = self.write(self.rest(reqwest::Method::PATCH, &format!("sync_vaults?user_id=eq.{}&{current}", self.user)).json(&json!({ "recovery_snapshot": snap })))?;
        Ok(!rows.is_empty())
    }

    fn create_pairing(&self, id: &str, spake_a: &[u8], _expires_at: i64) -> Result<(), String> {
        // The server sets the 5 minutes from its own clock (sync_pairings_lock).
        self.write(self.rest(reqwest::Method::POST, "sync_pairings").json(&json!({ "id": id, "spake_a": hex(spake_a) }))).map(|_| ())
    }

    fn waiting_pairing(&self) -> Result<Option<PairingRow>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, "sync_pairings?select=*&spake_b=is.null&used_at=is.null&order=created_at.desc&limit=1"))?;
        Ok(v.get(0).and_then(pairing_row))
    }

    fn burn_waiting(&self, now: i64) -> Result<(), String> {
        // used_at is set from the server's clock (sync_pairings_lock).
        self.write(self.rest(reqwest::Method::PATCH, "sync_pairings?spake_b=is.null&used_at=is.null").json(&json!({ "used_at": iso(now) }))).map(|_| ())
    }

    fn pairing(&self, id: &str) -> Result<Option<PairingRow>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, &format!("sync_pairings?select=*&id=eq.{id}")))?;
        Ok(v.get(0).and_then(pairing_row))
    }

    fn answer_pairing(&self, id: &str, spake_b: &[u8], joining_name: &str, _now: i64) -> Result<(), String> {
        let rows = self.write(self.rest(reqwest::Method::PATCH, &format!("sync_pairings?id=eq.{id}")).json(&json!({ "spake_b": hex(spake_b), "joining_name": joining_name })))?;
        if rows.is_empty() {
            return Err(crate::pairing::NO_PAIRING.into());
        }
        Ok(())
    }

    fn deliver(&self, id: &str, wrapped: &[u8]) -> Result<(), String> {
        let rows = self.write(self.rest(reqwest::Method::PATCH, &format!("sync_pairings?id=eq.{id}")).json(&json!({ "wrapped": hex(wrapped) })))?;
        if rows.is_empty() {
            return Err(crate::pairing::NO_PAIRING.into());
        }
        Ok(())
    }

    fn burn(&self, id: &str, now: i64) -> Result<(), String> {
        self.write(self.rest(reqwest::Method::PATCH, &format!("sync_pairings?id=eq.{id}&used_at=is.null")).json(&json!({ "used_at": iso(now) }))).map(|_| ())
    }

    fn stale_pairings(&self, before: i64) -> Result<Vec<String>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, &format!("sync_pairings?select=id&expires_at=lt.{}", iso(before))))?;
        Ok(v.as_array().map(|r| r.iter().filter_map(|x| x["id"].as_str().map(String::from)).collect()).unwrap_or_default())
    }

    fn delete_pairing(&self, id: &str) -> Result<(), String> {
        cloud::send(self.rest(reqwest::Method::DELETE, &format!("sync_pairings?id=eq.{id}"))).map(|_| ())
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<(), String> {
        let res = cloud::with_key(self.files.post(self.object(path)))
            .bearer_auth(&self.access)
            .header("Content-Type", "application/octet-stream")
            .header("x-upsert", "true")
            .body(data.to_vec())
            .send()
            .map_err(|_| OFFLINE.to_string())?;
        if !res.status().is_success() {
            return Err(cloud::error_text(res));
        }
        Ok(())
    }

    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = format!("{URL}/storage/v1/object/authenticated/{BUCKET}/{}/{path}", self.user);
        let res = cloud::with_key(self.files.get(url)).bearer_auth(&self.access).send().map_err(|_| OFFLINE.to_string())?;
        if !res.status().is_success() {
            return Err(cloud::error_text(res));
        }
        res.bytes().map(|b| b.to_vec()).map_err(|_| OFFLINE.to_string())
    }

    fn delete(&self, paths: &[String]) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let full: Vec<String> = paths.iter().map(|p| format!("{}/{p}", self.user)).collect();
        cloud::send(self.auth(self.http.delete(format!("{URL}/storage/v1/object/{BUCKET}"))).json(&json!({ "prefixes": full }))).map(|_| ())
    }

    fn delete_folder(&self, prefix: &str) -> Result<(), String> {
        let listed = cloud::send(
            self.auth(self.http.post(format!("{URL}/storage/v1/object/list/{BUCKET}")))
                .json(&json!({ "prefix": format!("{}/{prefix}", self.user), "limit": 1000 })),
        )?;
        let names: Vec<String> =
            listed.as_array().map(|r| r.iter().filter_map(|x| x["name"].as_str().map(|n| format!("{prefix}/{n}"))).collect()).unwrap_or_default();
        self.delete(&names)
    }

    fn key_row(&self, epoch: i64, holder: &str) -> Result<Option<Vec<u8>>, String> {
        crate::keys::Keys::key_row(self, epoch, holder)
    }
}

fn holder_filter(holder: &str) -> Result<&str, String> {
    if holder == crate::keys::BACK {
        Ok(holder)
    } else {
        device_filter(holder)
    }
}

impl crate::keys::Keys for Supabase {
    fn user_id(&self) -> &str {
        &self.user
    }

    fn vault_keys(&self) -> Result<Option<crate::keys::VaultKeys>, String> {
        let v = cloud::send(self.rest(reqwest::Method::GET, "sync_vaults?select=epoch,recovery_public"))?;
        Ok(v.get(0).map(|r| crate::keys::VaultKeys { epoch: r["epoch"].as_i64().unwrap_or(1), recovery_public: bytes(&r["recovery_public"]) }))
    }

    fn key_row(&self, epoch: i64, holder: &str) -> Result<Option<Vec<u8>>, String> {
        let holder = holder_filter(holder)?;
        let v = cloud::send(self.rest(reqwest::Method::GET, &format!("sync_keys?select=wrapped&epoch=eq.{epoch}&holder=eq.{holder}")))?;
        Ok(v.get(0).and_then(|r| bytes(&r["wrapped"])))
    }

    fn device_rows(&self) -> Result<Vec<crate::keys::DeviceKeyRow>, String> {
        // With each device's live note: the server needs 20261203140000_sync_live_seals.sql.
        let (v, server_now) = self.dated(self.rest(reqwest::Method::GET, "sync_devices?select=id,name,public_key,key_epoch,revoked_at,live,live_at&order=created_at"))?;
        Ok(v.as_array().map(|rows| rows.iter().filter_map(|r| device_key_row(r, server_now)).collect()).unwrap_or_default())
    }

    fn publish_key(&self, device: &str, sealed: &[u8], epoch: i64) -> Result<(), String> {
        let device = device_filter(device)?;
        self.write(
            self.rest(reqwest::Method::PATCH, &format!("sync_devices?id=eq.{device}"))
                .json(&json!({ "public_key": hex(sealed), "key_epoch": epoch, "session_id": session_of(&self.access) })),
        )
        .and_then(|rows| if rows.is_empty() { Err("This device isn't on the account's device list.".into()) } else { Ok(()) })
    }

    fn remove(&self, target: &str, new_epoch: i64, recovery_wrapped: &[u8], recovery_public: &[u8], wraps: &[(String, Vec<u8>)]) -> Result<(), String> {
        let target = device_filter(target)?;
        let keys: Vec<Value> = wraps.iter().map(|(h, w)| json!({ "holder": h, "wrapped": hex(w) })).collect();
        cloud::send(self.rest(reqwest::Method::POST, "rpc/sync_remove").json(&json!({
            "target": target,
            "new_epoch": new_epoch,
            "recovery_wrapped": hex(recovery_wrapped),
            "recovery_public": hex(recovery_public),
            "keys": keys,
        })))
        .map(|_| ())
    }
}

impl crate::gcal::lease::Leases for Supabase {
    fn take(&self, device: &str, seconds: i64) -> Result<crate::gcal::lease::Lease, String> {
        let device = device_filter(device)?;
        let v = cloud::send(self.rest(reqwest::Method::POST, "rpc/calendar_lease_take").json(&json!({ "device": device, "seconds": seconds })))?;
        let row = v.as_array().and_then(|r| r.first()).ok_or("The calendar lease didn't answer.")?;
        Ok(crate::gcal::lease::Lease {
            device: row["device_id"].as_str().ok_or("The calendar lease didn't answer.")?.to_string(),
            taken_at: row["taken_at"].as_str().unwrap_or_default().to_string(),
        })
    }

    fn release(&self, device: &str) -> Result<(), String> {
        let device = device_filter(device)?;
        cloud::send(self.rest(reqwest::Method::POST, "rpc/calendar_lease_release").json(&json!({ "device": device }))).map(|_| ())
    }
}

/// A device row for key handling, with its live note and the note's age by the server's clock
/// (`server_now`, from the reply's Date; 0 when unknown, and then no note is read).
fn device_key_row(r: &Value, server_now: i64) -> Option<crate::keys::DeviceKeyRow> {
    let live_age_ms = ms(&r["live_at"]).filter(|_| server_now > 0).map(|at| server_now - at);
    Some(crate::keys::DeviceKeyRow {
        id: r["id"].as_str()?.into(),
        name: r["name"].as_str()?.into(),
        public_key: bytes(&r["public_key"]),
        key_epoch: r["key_epoch"].as_i64(),
        revoked: !r["revoked_at"].is_null(),
        live: live_age_ms.and(bytes(&r["live"])),
        live_age_ms,
    })
}

/// The server's clock from a reply's Date header.
fn server_time(res: &reqwest::blocking::Response) -> Option<i64> {
    res.headers()
        .get(reqwest::header::DATE)
        .and_then(|d| d.to_str().ok())
        .and_then(|d| chrono::DateTime::parse_from_rfc2822(d).ok())
        .map(|t| t.timestamp_millis())
}

/// Only a device id this device made (32 hex) goes into a filter.
fn device_filter(id: &str) -> Result<&str, String> {
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id)
    } else {
        Err("This device's id is damaged.".into())
    }
}

fn op_row(v: &Value) -> Option<OpRow> {
    Some(OpRow {
        id: v["id"].as_i64()?,
        device: v["device_id"].as_str()?.to_string(),
        epoch: v["epoch"].as_i64()?,
        batch: v["batch"].as_str()?.to_string(),
        body: bytes(&v["body"])?,
        created_at: ms(&v["created_at"])?,
    })
}

impl Ops for Supabase {
    fn user_id(&self) -> &str {
        &self.user
    }

    fn push(&self, device: &str, epoch: i64, batch: &str, body: &[u8]) -> Result<i64, String> {
        let device = device_filter(device)?;
        // created_at is the server's (sync_ops_stamp); a removed device is refused by the policy.
        let res = self
            .rest(reqwest::Method::POST, "sync_ops?select=id")
            .header("Prefer", "return=representation")
            .json(&json!({ "device_id": device, "epoch": epoch, "batch": batch, "body": hex(body) }))
            .send()
            .map_err(|_| OFFLINE.to_string())?;
        if !res.status().is_success() {
            return Err(cloud::error_text(res));
        }
        let v: Value = res.json().map_err(|_| OFFLINE.to_string())?;
        v.get(0).and_then(|r| r["id"].as_i64()).ok_or_else(|| "Sanctum's server didn't confirm the changes it got.".to_string())
    }

    fn pull(&self, after: i64, not_from: &str, limit: usize) -> Result<(Vec<OpRow>, i64), String> {
        let not_from = device_filter(not_from)?;
        let res = self
            .rest(reqwest::Method::GET, &format!("sync_ops?select=id,device_id,epoch,batch,body,created_at&id=gt.{after}&device_id=neq.{not_from}&order=id.asc&limit={limit}"))
            .send()
            .map_err(|_| OFFLINE.to_string())?;
        if !res.status().is_success() {
            return Err(cloud::error_text(res));
        }
        // The server's clock, from its reply, decides which batches have settled.
        let server_now = server_time(&res).ok_or("Sanctum's server didn't say what time it is.")?;
        let v: Value = res.json().map_err(|_| OFFLINE.to_string())?;
        let rows = v.as_array().map(|r| r.iter().filter_map(op_row).collect()).unwrap_or_default();
        Ok((rows, server_now))
    }

    fn ack(&self, device: &str, cursor: i64) -> Result<(), String> {
        let device = device_filter(device)?;
        self.write(
            self.rest(reqwest::Method::PATCH, &format!("sync_devices?id=eq.{device}"))
                .json(&json!({ "last_op_id": cursor, "last_seen_at": iso(chrono::Utc::now().timestamp_millis()), "session_id": session_of(&self.access) })),
        )
        .map(|_| ())
    }

    fn missed(&self, device: &str) -> Result<bool, String> {
        let device = device_filter(device)?;
        let v = cloud::send(self.rest(reqwest::Method::GET, &format!("sync_devices?select=missed&id=eq.{device}")))?;
        Ok(v.get(0).and_then(|r| r["missed"].as_bool()).unwrap_or(false))
    }

    fn caught_up(&self, device: &str) -> Result<(), String> {
        let device = device_filter(device)?;
        self.write(self.rest(reqwest::Method::PATCH, &format!("sync_devices?id=eq.{device}")).json(&json!({ "missed": false }))).map(|_| ())
    }

    fn compact(&self) -> Result<(), String> {
        // sync_compact works out what's safe to delete from the server's own rows.
        self.write(self.rest(reqwest::Method::POST, "rpc/sync_compact").json(&json!({}))).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_back_from_postgrest() {
        let v = json!({
            "id": "ab", "spake_a": "0a0b", "spake_b": null, "joining_name": null, "wrapped": "ff",
            "expires_at": "2026-12-01T12:05:00.000+00:00", "used_at": null
        });
        let p = pairing_row(&v).unwrap();
        assert_eq!((p.spake_a, p.spake_b, p.wrapped), (vec![10, 11], None, Some(vec![255])));
        assert_eq!(iso(p.expires_at), "2026-12-01T12:05:00.000Z");
        assert!(pairing_row(&json!({ "id": "ab", "spake_a": "zz", "expires_at": "2026-12-01T12:05:00Z" })).is_none());
    }

    #[test]
    fn device_rows_carry_the_live_note_and_its_age_by_the_servers_clock() {
        let v = json!({ "id": "a".repeat(32), "name": "Desk", "public_key": null, "key_epoch": null, "revoked_at": null, "live": "00ff", "live_at": "2026-12-03T10:00:00+00:00" });
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-03T10:00:30+00:00").unwrap().timestamp_millis();
        let r = device_key_row(&v, at).unwrap();
        assert_eq!((r.live, r.live_age_ms), (Some(vec![0, 255]), Some(30_000)));
        // Cleared, or the server's clock unknown: no note.
        let cleared = json!({ "id": "a".repeat(32), "name": "Desk", "revoked_at": null, "live": null, "live_at": null });
        assert_eq!(device_key_row(&cleared, at).unwrap().live, None);
        assert_eq!(device_key_row(&v, 0).unwrap().live, None);
    }

    #[test]
    fn op_rows_read_back_and_device_ids_are_checked() {
        let v = json!({ "id": 7, "device_id": "a".repeat(32), "epoch": 1, "batch": "b".repeat(32), "body": "00ff", "created_at": "2026-12-02T10:00:00+00:00" });
        let r = op_row(&v).unwrap();
        assert_eq!((r.id, r.epoch, r.body), (7, 1, vec![0, 255]));
        assert!(device_filter(&"a".repeat(32)).is_ok());
        for bad in ["", "abc", &format!("{}&x=1", "a".repeat(28)), &"g".repeat(32)] {
            assert!(device_filter(bad).is_err(), "{bad}");
        }
    }
}
