CREATE TABLE mcp_membership_change_previews (
    preview_digest text PRIMARY KEY CHECK (preview_digest ~ '^[0-9a-f]{64}$'),
    household_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    target_id uuid NOT NULL,
    action text NOT NULL CHECK (action IN ('leave', 'remove_member', 'transfer_ownership')),
    actor_joined_at timestamptz NOT NULL,
    target_joined_at timestamptz NOT NULL,
    household_revision bigint NOT NULL CHECK (household_revision > 0),
    summary text NOT NULL,
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (household_id, actor_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, target_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    CHECK ((action = 'leave') = (actor_id = target_id))
);

CREATE INDEX mcp_membership_change_previews_by_expiry
    ON mcp_membership_change_previews (expires_at);
CREATE INDEX mcp_membership_change_previews_by_actor
    ON mcp_membership_change_previews (household_id, actor_id, expires_at);
CREATE INDEX mcp_membership_change_previews_by_target
    ON mcp_membership_change_previews (household_id, target_id);
