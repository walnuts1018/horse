ALTER TABLE mcp_purchase_correction_proposals
    ADD COLUMN superseded_by uuid,
    ADD CONSTRAINT mcp_purchase_correction_proposals_identity
        UNIQUE (household_id, purchase_id, id),
    ADD CONSTRAINT mcp_purchase_correction_proposals_superseded_fk
        FOREIGN KEY (household_id, purchase_id, superseded_by)
        REFERENCES mcp_purchase_correction_proposals (household_id, purchase_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    ADD CONSTRAINT mcp_purchase_correction_proposals_superseded_check
        CHECK (superseded_by IS NULL OR (superseded_by <> id AND approval IS NULL));
