CREATE TABLE mcp_purchase_correction_proposal_batches (
    household_id uuid NOT NULL,
    proposed_by uuid NOT NULL,
    idempotency_key text NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    request_fingerprint bytea NOT NULL CHECK (octet_length(request_fingerprint) = 32),
    proposals jsonb NOT NULL CHECK (jsonb_typeof(proposals) = 'array'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (household_id, proposed_by, idempotency_key),
    FOREIGN KEY (household_id, proposed_by) REFERENCES household_members(household_id, member_id)
        ON DELETE CASCADE
);
