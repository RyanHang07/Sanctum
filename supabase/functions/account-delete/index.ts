// Deletes the signed-in account (v0.1, required for Google's OAuth policy). Every row that
// belongs to it goes with it: profile, partner links both ways, invites, PIN, unlock requests,
// and notifications all cascade from auth.users. Data on the user's own PC is untouched.
// Self-contained (no _shared import) so it deploys without the email templates.
import "jsr:@supabase/functions-js/edge-runtime.d.ts";
import { createClient } from "npm:@supabase/supabase-js@2";

const cors = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Headers": "authorization, x-client-info, apikey, content-type",
  "Access-Control-Allow-Methods": "POST, OPTIONS",
};
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { ...cors, "Content-Type": "application/json" } });
const fail = (error: string, status = 400) => json({ error }, status);

Deno.serve(async (req) => {
  if (req.method === "OPTIONS") return new Response("ok", { headers: cors });
  if (req.method !== "POST") return fail("Use POST.", 405);
  const db = createClient(Deno.env.get("SUPABASE_URL")!, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!, { auth: { persistSession: false } });
  const jwt = (req.headers.get("Authorization") ?? "").replace(/^Bearer\s+/i, "");
  const { data } = jwt ? await db.auth.getUser(jwt) : { data: { user: null } };
  const user = data.user;
  if (!user) return fail("Sign in first.", 401);
  const { confirm } = await req.json().catch(() => ({}));
  if (confirm !== "delete") return fail("Confirm the deletion first.");
  // Every sign-in ends first (review E6): sync's file writes need a live session, so no device
  // can upload between the sweep below and the delete.
  const { error: out } = await db.auth.admin.signOut(jwt, "global");
  if (out) return fail("Couldn't delete the account. Try again.", 500);
  // Sync's encrypted snapshots go next (2026-12-01): storage files don't cascade with the user.
  const gone = await removeFolder(db, "sync-snapshots", user.id);
  if (!gone) return fail("Couldn't delete the account. Try again.", 500);
  const { error } = await db.auth.admin.deleteUser(user.id);
  if (error) return fail("Couldn't delete the account. Try again.", 500);
  return json({ deleted: true });
});

const PAGE = 1000;

// Every file under <bucket>/<prefix>, folders included (join/<id>/<i>, recovery/<id>/<i>).
async function removeFolder(db: ReturnType<typeof createClient>, bucket: string, prefix: string): Promise<boolean> {
  const files: string[] = [];
  const walk = async (dir: string): Promise<boolean> => {
    // A page at a time (review E6): a folder can hold more than one page.
    for (let offset = 0; ; offset += PAGE) {
      const { data, error } = await db.storage.from(bucket).list(dir, { limit: PAGE, offset });
      if (error) return false;
      for (const item of data ?? []) {
        const path = `${dir}/${item.name}`;
        // Folders have no id.
        if (item.id === null) {
          if (!(await walk(path))) return false;
        } else files.push(path);
      }
      if ((data ?? []).length < PAGE) return true;
    }
  };
  if (!(await walk(prefix))) return false;
  for (let i = 0; i < files.length; i += 100) {
    const { error } = await db.storage.from(bucket).remove(files.slice(i, i + 100));
    if (error) return false;
  }
  return true;
}
