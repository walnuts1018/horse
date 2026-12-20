ALTER TABLE mcp_purchase_correction_proposals
    DROP CONSTRAINT mcp_purchase_correction_proposals_withdrawal_check,
    ADD CONSTRAINT mcp_purchase_correction_proposals_withdrawal_check
        CHECK (
            (withdrawn_at IS NULL AND withdrawn_by IS NULL AND withdrawn_purchase_revision IS NULL)
            OR (
                withdrawn_at IS NOT NULL AND withdrawn_by IS NOT NULL
                AND withdrawn_purchase_revision IS NOT NULL AND withdrawn_purchase_revision > 0
                AND approval IS NULL
            )
        );
