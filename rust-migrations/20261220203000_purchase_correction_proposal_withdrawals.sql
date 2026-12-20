ALTER TABLE mcp_purchase_correction_proposals
    ADD COLUMN withdrawn_at timestamptz,
    ADD COLUMN withdrawn_by uuid,
    ADD COLUMN withdrawn_purchase_revision bigint,
    ADD CONSTRAINT mcp_purchase_correction_proposals_withdrawer_fk
        FOREIGN KEY (household_id, withdrawn_by)
        REFERENCES household_members (household_id, member_id),
    ADD CONSTRAINT mcp_purchase_correction_proposals_withdrawal_check
        CHECK (
            (withdrawn_at IS NULL AND withdrawn_by IS NULL AND withdrawn_purchase_revision IS NULL)
            OR (
                withdrawn_at IS NOT NULL AND withdrawn_by IS NOT NULL
                AND withdrawn_purchase_revision IS NOT NULL AND withdrawn_purchase_revision > 0
                AND approval IS NULL AND superseded_by IS NULL
            )
        );
