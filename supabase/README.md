# Sanctum cloud

The optional account, accountability partner, and shared notes (SPEC 4.6, 5.2), on your own
Supabase project. Setup steps: docs/self-hosting.md.

- `migrations/`: the schema, applied in order (`supabase db push`). Every table has RLS; `pins`
  has no policies (Edge Functions only). The two `note_shares` migrations hold shared notes as
  ciphertext only (the key stays in the link), with images in the private `note-shares` bucket.
- `functions/`: Edge Functions, all behind a signed-in JWT.
  - `invite`: `peek` shows who sent an invite; `accept` links the partner and sets their
    PIN (argon2id).
  - `pin-set`: the partner resets their PIN.
  - `notify`: stores a partner notification and emails it through Brevo.
  - `unlock-respond`: the partner approves or denies an early unlock with their PIN (3 wrong
    tries lock approvals for 30 minutes; requests expire after 30 minutes).
  - `account-delete`: deletes the signed-in account; everything it owns cascades. Data on the
    user's PC is untouched.
  - `_shared/`: code the functions share, including `email.ts`, which also generates
    `templates/` (`npm run email:templates`).
- `tests/`: SQL tests for the sync rules, run in a throwaway Postgres container with
  `powershell -File supabase/tests/run.ps1` (needs Docker). `stub.sql` stands in for the parts
  of Supabase's `auth` and `storage` schemas the sync migrations use.
- `templates/`: the sign-in email templates to paste into Authentication > Email Templates.
- `config.jsonc`: the local stack (`npx --yes supabase@3.5.0 start`, Docker) that the two-device sync test
  runs against, on ports 55321 to 55329 with email confirmation off and code emails in Mailpit.
  See `scripts/synctest/README.md`. It doesn't configure the live project.

Secrets (set in the Supabase dashboard > Edge Functions > Secrets, never in this repo):
- `BREVO_API_KEY`, `BREVO_SENDER`: turn on partner emails. Without them notifications are
  stored, not emailed.
- `PARTNER_APP_URL`: the deployed partner page, linked from emails.

`SUPABASE_URL` and `SUPABASE_SERVICE_ROLE_KEY` are provided to the functions by Supabase.
