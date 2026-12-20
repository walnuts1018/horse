CREATE TABLE mcp_household_creation_requests (
    actor_id uuid NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    idempotency_key uuid NOT NULL,
    requested_name text NOT NULL CHECK (char_length(requested_name) BETWEEN 1 AND 120),
    household_id uuid REFERENCES households(id) ON DELETE SET NULL,
    PRIMARY KEY (actor_id, idempotency_key)
);

CREATE INDEX mcp_household_creation_requests_by_household
    ON mcp_household_creation_requests (household_id) WHERE household_id IS NOT NULL;
