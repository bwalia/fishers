-- The match week on autopilot: the assistant picks the side a set number of
-- hours before each fixture, and either leaves it for a captain to publish or
-- announces it, as the club's selection_autonomy says. 0 is off, which is
-- where every club starts: nothing happens on a club's behalf until its
-- secretary asks for it.
ALTER TABLE clubs
    ADD COLUMN IF NOT EXISTS autopick_lead_hours INT NOT NULL DEFAULT 0
        CHECK (autopick_lead_hours BETWEEN 0 AND 336);

-- When the assistant last tried to pick this fixture's side, so it tries once.
ALTER TABLE events ADD COLUMN IF NOT EXISTS autopicked_at TIMESTAMPTZ;
