-- A club takes cards with its own restricted Stripe key, the default way, or
-- through Stripe Connect as before. See docs/CLUB_OWN_STRIPE_KEY_PLAN.md.
--
-- The key itself and its webhook signing secret live in Vault, one secret per
-- club. Nothing here is a secret: the account id names an account and cannot
-- move money, and four characters of a key cannot be used for anything.

-- The account the club's own key belongs to. Set only after the key has been
-- checked with Stripe and stored in Vault.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_own_account_id TEXT;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_own_account_name TEXT;
-- The last four characters, so the secretary can tell which key is in use.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_key_last4 TEXT;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_key_livemode BOOLEAN;
-- `ok` until Stripe refuses the key (deleted, rolled, permissions taken away),
-- then `invalid` until a working one is saved.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_key_status TEXT
    CHECK (stripe_key_status IN ('ok', 'invalid'));
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_key_verified_at TIMESTAMPTZ;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_key_set_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- One way to take cards at a time: the club's own key, or Connect.
ALTER TABLE clubs DROP CONSTRAINT IF EXISTS clubs_one_stripe_mode;
ALTER TABLE clubs ADD CONSTRAINT clubs_one_stripe_mode
    CHECK (stripe_own_account_id IS NULL OR stripe_account_id IS NULL);

-- One club per Stripe account, as for Connect: a club's own webhook is matched
-- back to it by this id.
CREATE UNIQUE INDEX IF NOT EXISTS clubs_stripe_own_account_unique
    ON clubs (stripe_own_account_id) WHERE stripe_own_account_id IS NOT NULL;

-- Which way each payment was opened: `own_key` or `connect`. NULL is the
-- platform's own account (local development, and payments from before).
ALTER TABLE payments ADD COLUMN IF NOT EXISTS stripe_route TEXT
    CHECK (stripe_route IN ('own_key', 'connect'));

-- Re-authenticating before a key is added, replaced or removed. Wrong
-- passwords are counted so the step cannot be guessed at.
CREATE TABLE IF NOT EXISTS step_up_failures (
    id BIGSERIAL PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS step_up_failures_recent ON step_up_failures (user_id, at);

-- A one-time code for re-authenticating, for people who sign in without a
-- password (Google, Apple, WhatsApp). Its own channel, so a code sent for
-- anything else can never stand in for it.
--
-- 'reset' is restored here too: 20261122000001 rewrote this constraint
-- without it, so password-reset codes could no longer be stored.
ALTER TABLE verification_codes DROP CONSTRAINT IF EXISTS verification_codes_channel_check;
ALTER TABLE verification_codes
    ADD CONSTRAINT verification_codes_channel_check
    CHECK (channel IN ('email', 'phone', 'signin', 'reset', 'step_up'));
