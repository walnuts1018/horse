ALTER TABLE mcp_purchase_review_previews
    ALTER COLUMN grant_id DROP NOT NULL,
    ADD COLUMN household_id uuid,
    ADD COLUMN member_id uuid,
    ADD COLUMN membership_joined_at timestamptz,
    ADD FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    ADD CONSTRAINT mcp_purchase_review_previews_have_one_identity CHECK (
        (grant_id IS NOT NULL AND household_id IS NULL AND member_id IS NULL AND membership_joined_at IS NULL)
        OR
        (grant_id IS NULL AND household_id IS NOT NULL AND member_id IS NOT NULL AND membership_joined_at IS NOT NULL)
    );

CREATE INDEX mcp_purchase_review_previews_by_membership_expiry
    ON mcp_purchase_review_previews (household_id, member_id, expires_at)
    WHERE household_id IS NOT NULL;
