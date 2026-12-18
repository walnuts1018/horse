CREATE TABLE agent_tokens (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 120),
    token_sha256 bytea NOT NULL UNIQUE CHECK (octet_length(token_sha256) = 32),
    can_read boolean NOT NULL DEFAULT false,
    can_write_pending boolean NOT NULL DEFAULT false,
    can_write_document boolean NOT NULL DEFAULT false,
    issued_by_member_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz,
    revoked_by_member_id uuid,
    UNIQUE (household_id, id),
    FOREIGN KEY (household_id, issued_by_member_id)
        REFERENCES household_members (household_id, member_id),
    FOREIGN KEY (household_id, revoked_by_member_id)
        REFERENCES household_members (household_id, member_id),
    CHECK (can_read OR can_write_pending OR can_write_document),
    CHECK ((revoked_at IS NULL) = (revoked_by_member_id IS NULL))
);
