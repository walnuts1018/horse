CREATE TABLE mcp_receipt_uploads (
    token_digest text PRIMARY KEY CHECK (token_digest ~ '^[0-9a-f]{64}$'),
    household_id uuid NOT NULL,
    member_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    file_name text NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 255),
    media_type text NOT NULL CHECK (media_type IN ('image/jpeg', 'image/png', 'image/webp')),
    byte_length integer NOT NULL CHECK (byte_length BETWEEN 1 AND 20971520),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE
);

CREATE INDEX mcp_receipt_uploads_by_expiry ON mcp_receipt_uploads (expires_at);
CREATE INDEX mcp_receipt_uploads_by_member
    ON mcp_receipt_uploads (household_id, member_id, expires_at);
