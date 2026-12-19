ALTER TABLE mcp_purchase_correction_proposals
    ADD COLUMN approval jsonb;

CREATE TABLE purchase_correction_batch_previews (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    member_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    payload jsonb NOT NULL,
    applied_at timestamptz,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id)
        ON DELETE CASCADE
);

CREATE INDEX purchase_correction_batch_previews_expiry
    ON purchase_correction_batch_previews (household_id, member_id, expires_at);
