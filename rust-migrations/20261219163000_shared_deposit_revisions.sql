ALTER TABLE shared_deposits
    ADD CONSTRAINT shared_deposits_household_id_id_key UNIQUE (household_id, id);

CREATE TABLE shared_deposit_revisions (
    household_id uuid NOT NULL,
    deposit_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision >= 2),
    state text NOT NULL CHECK (state IN ('active', 'cancelled')),
    member_id uuid NOT NULL,
    amount_yen bigint NOT NULL CHECK (amount_yen BETWEEN 1 AND 1000000000000),
    occurred_at timestamptz NOT NULL,
    description text CHECK (length(description) BETWEEN 1 AND 200),
    reason text NOT NULL CHECK (length(reason) BETWEEN 1 AND 200),
    recorded_by_member_id uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    idempotency_key text NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    PRIMARY KEY (household_id, deposit_id, revision),
    UNIQUE (household_id, idempotency_key),
    FOREIGN KEY (household_id, deposit_id) REFERENCES shared_deposits(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, recorded_by_member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE
);

CREATE VIEW current_shared_deposits AS
SELECT deposit.household_id, deposit.id,
       COALESCE(latest.revision, 1) AS revision,
       COALESCE(latest.state, 'active') AS state,
       COALESCE(latest.member_id, deposit.member_id) AS member_id,
       COALESCE(latest.amount_yen, deposit.amount_yen) AS amount_yen,
       COALESCE(latest.occurred_at, deposit.occurred_at) AS occurred_at,
       CASE WHEN latest.revision IS NULL THEN deposit.description ELSE latest.description END AS description
FROM shared_deposits deposit
LEFT JOIN LATERAL (
    SELECT revision, state, member_id, amount_yen, occurred_at, description
    FROM shared_deposit_revisions
    WHERE household_id = deposit.household_id AND deposit_id = deposit.id
    ORDER BY revision DESC
    LIMIT 1
) latest ON true;
