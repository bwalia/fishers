-- A club takes card payments into its own Stripe account (Stripe Connect,
-- Standard accounts, direct charges). See docs/STRIPE_CARD_PAYMENTS_PLAN.md §4.
--
-- Only the account id is stored. It is not a secret: it names the account,
-- it cannot move money. Stripe holds the club's details and bank account;
-- we never see them. Everything here is additive and nullable, so an app or
-- a server from before this change reads the same rows it always did.

ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_account_id TEXT;
-- Mirrors Stripe's own flags, kept up to date by `account.updated`. A card
-- button is drawn only while `stripe_charges_enabled` is true.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_charges_enabled BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_details_submitted BOOLEAN NOT NULL DEFAULT FALSE;
-- The name Stripe shows for the account, so the committee can see whose
-- account the money is going to without opening Stripe.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_account_name TEXT;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_connected_at TIMESTAMPTZ;
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS stripe_connected_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- One club per Stripe account. A webhook from a connected account is matched
-- back to its club by this id, and two clubs sharing one would make that
-- ambiguous: whose "account deauthorised" is it?
CREATE UNIQUE INDEX IF NOT EXISTS clubs_stripe_account_unique
    ON clubs (stripe_account_id) WHERE stripe_account_id IS NOT NULL;

-- Which account took each payment. NULL is the platform's own account, as
-- every payment before this change was. The webhook refuses an event from an
-- account that isn't the one recorded here.
ALTER TABLE payments ADD COLUMN IF NOT EXISTS stripe_account_id TEXT;
