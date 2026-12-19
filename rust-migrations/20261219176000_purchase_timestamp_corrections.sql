CREATE TABLE purchase_timestamp_corrections (
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    base_revision bigint NOT NULL CHECK (base_revision > 0),
    member_id uuid NOT NULL,
    before_occurred_at timestamptz NOT NULL,
    before_date_precision text NOT NULL CHECK (before_date_precision IN ('DATE_ONLY', 'DATE_TIME')),
    occurred_at timestamptz NOT NULL,
    changed_at timestamptz NOT NULL,
    PRIMARY KEY (household_id, purchase_id, base_revision),
    FOREIGN KEY (household_id, purchase_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id),
    CHECK ((before_occurred_at AT TIME ZONE 'Asia/Tokyo')::date = (occurred_at AT TIME ZONE 'Asia/Tokyo')::date),
    CHECK (before_occurred_at <= changed_at AND occurred_at <= changed_at)
);
