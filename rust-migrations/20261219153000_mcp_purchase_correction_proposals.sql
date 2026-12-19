CREATE TABLE mcp_purchase_correction_proposals (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    proposed_by uuid NOT NULL,
    base_revision bigint NOT NULL CHECK (base_revision > 0),
    idempotency_key text NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    reason text NOT NULL CHECK (length(reason) BETWEEN 1 AND 2000),
    previous jsonb NOT NULL,
    proposed jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (household_id, proposed_by, idempotency_key),
    FOREIGN KEY (household_id, purchase_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, proposed_by) REFERENCES household_members(household_id, member_id)
);

CREATE INDEX mcp_purchase_correction_proposals_by_purchase
    ON mcp_purchase_correction_proposals (household_id, purchase_id, created_at DESC, id DESC);
