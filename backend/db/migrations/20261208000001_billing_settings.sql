-- How the Club plan is paid for, set on the admin page instead of in the vault:
-- the prices, the Stripe account, and the bank account a club can pay a year
-- into by transfer. One row; the admin page writes it, nothing else does.
CREATE TABLE IF NOT EXISTS billing_settings (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    -- The prices in minor units; NULL is "not sold that way". GBP throughout.
    price_month_amount BIGINT,
    price_year_amount BIGINT,
    currency TEXT NOT NULL DEFAULT 'gbp',
    -- The Stripe secret key and the webhook's signing secret, sealed together
    -- as JSON (see services::payout_crypto). Never stored in the clear.
    secrets_sealed BYTEA,
    secrets_key_id TEXT,
    -- "sk_live_…a1b2": enough to recognise the key, not to use it.
    key_hint TEXT,
    -- What the key opened, so a different account or mode starts afresh
    -- rather than pointing at objects that don't exist there.
    account_id TEXT,
    account_name TEXT,
    livemode BOOLEAN,
    charges_enabled BOOLEAN,
    -- Made in Stripe by the server.
    product_id TEXT,
    price_month_id TEXT,
    price_year_id TEXT,
    portal_configuration_id TEXT,
    webhook_endpoint_id TEXT,
    -- What went wrong the last time it was saved, in Stripe's words.
    problem TEXT,
    -- Where a club sends a year's payment. Shown to secretaries; not secret.
    bank_account_name TEXT,
    bank_sort_code TEXT,
    bank_account_number TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- A year of the plan paid by bank transfer runs to here. Extended a year at a
-- time when the admin confirms the money arrived.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS plan_paid_until TIMESTAMPTZ;

-- A secretary saying "we've sent it", and the admin's answer.
CREATE TABLE IF NOT EXISTS club_plan_transfers (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    club_id UUID NOT NULL REFERENCES clubs(id) ON DELETE CASCADE,
    amount BIGINT NOT NULL,
    currency TEXT NOT NULL,
    reference TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'confirmed', 'rejected')),
    claimed_by UUID REFERENCES users(id) ON DELETE SET NULL,
    claimed_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    decided_by UUID REFERENCES users(id) ON DELETE SET NULL,
    decided_at TIMESTAMPTZ,
    -- On confirming: the date the club's plan now runs to.
    covers_until TIMESTAMPTZ
);
-- One claim waiting at a time per club: a double tap is not two years.
CREATE UNIQUE INDEX IF NOT EXISTS club_plan_transfers_one_pending
    ON club_plan_transfers (club_id) WHERE status = 'pending';
