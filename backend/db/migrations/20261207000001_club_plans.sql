-- The Club plan. Everything a club needs to run its cricket stays free; the
-- treasurer's tools (statement import, the books) and the AI assistant come
-- with the plan. A club has it while it is inside its free period or while it
-- holds a live Stripe subscription.

-- Clubs here before billing are free until the founding date: the end of
-- 31 March in the UK, which is on summer time (+01) by then. Clubs made after
-- it get 30 days from the day they start; until that date passes, they get the
-- founding date too, so a club started a week before billing goes live is not
-- asked to pay a week later.
ALTER TABLE clubs
    ADD COLUMN IF NOT EXISTS plan_free_until TIMESTAMPTZ NOT NULL
        DEFAULT TIMESTAMPTZ '2027-03-31 23:59:59+01';
ALTER TABLE clubs
    ALTER COLUMN plan_free_until
        SET DEFAULT GREATEST(NOW() + INTERVAL '30 days', TIMESTAMPTZ '2027-03-31 23:59:59+01');

-- One subscription per club, as Stripe last described it. Written only by the
-- signed webhook: nothing a person sends can make a club paid.
CREATE TABLE IF NOT EXISTS club_subscriptions (
    club_id UUID PRIMARY KEY REFERENCES clubs(id) ON DELETE CASCADE,
    stripe_customer_id TEXT NOT NULL,
    stripe_subscription_id TEXT NOT NULL UNIQUE,
    -- Stripe's word: active, trialing, past_due, canceled, unpaid, incomplete…
    status TEXT NOT NULL,
    -- 'month' or 'year'.
    billing_interval TEXT,
    current_period_end TIMESTAMPTZ,
    cancel_at_period_end BOOLEAN NOT NULL DEFAULT FALSE,
    -- The price's list amount in minor units, and its currency: what the
    -- admin page adds up as monthly revenue. Before any promotion code.
    unit_amount BIGINT,
    currency TEXT,
    -- When Stripe made the event this row came from. Webhooks arrive out of
    -- order; an older one must not undo a newer one.
    stripe_event_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- The nearest "your free period ends soon" warning already sent: 30, 14, 3,
-- or 0 for "it has ended". NULL until the first one goes.
ALTER TABLE clubs ADD COLUMN IF NOT EXISTS plan_reminder_sent INT;
