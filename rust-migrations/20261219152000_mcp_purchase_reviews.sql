CREATE TABLE mcp_purchase_review_permissions (
    household_id uuid NOT NULL,
    member_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    grant_id uuid NOT NULL UNIQUE,
    PRIMARY KEY (household_id, member_id),
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE
);

CREATE TABLE mcp_purchase_review_previews (
    id uuid PRIMARY KEY,
    grant_id uuid NOT NULL REFERENCES mcp_purchase_review_permissions(grant_id) ON DELETE CASCADE,
    action text NOT NULL CHECK (action IN ('confirm', 'reject', 'delete')),
    expires_at timestamptz NOT NULL,
    payload jsonb NOT NULL
);

CREATE INDEX mcp_purchase_review_previews_by_expiry
    ON mcp_purchase_review_previews (grant_id, expires_at);

CREATE TABLE mcp_purchase_review_actions (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    actor_id uuid NOT NULL REFERENCES members(id),
    action text NOT NULL CHECK (action IN ('confirm', 'reject', 'delete')),
    agent_display_name text,
    purchase_rows jsonb NOT NULL,
    acted_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX mcp_purchase_review_actions_by_household_time
    ON mcp_purchase_review_actions (household_id, acted_at DESC);

CREATE INDEX mcp_purchase_review_actions_by_purchase
    ON mcp_purchase_review_actions USING gin (purchase_rows jsonb_path_ops);
