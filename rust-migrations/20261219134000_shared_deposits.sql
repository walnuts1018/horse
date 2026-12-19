CREATE TABLE shared_deposits (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    member_id uuid NOT NULL,
    created_by_member_id uuid NOT NULL,
    amount_yen bigint NOT NULL CHECK (amount_yen BETWEEN 1 AND 1000000000000),
    occurred_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    idempotency_key text NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, created_by_member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    UNIQUE (household_id, idempotency_key)
);

CREATE INDEX shared_deposits_household_occurred_at ON shared_deposits (household_id, occurred_at);
