CREATE TABLE mcp_document_downloads (
    token_digest text PRIMARY KEY CHECK (token_digest ~ '^[0-9a-f]{64}$'),
    household_id uuid NOT NULL,
    member_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    document_id uuid NOT NULL,
    subject text NOT NULL,
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, document_id)
        REFERENCES source_documents(household_id, id) ON DELETE CASCADE
);

CREATE INDEX mcp_document_downloads_by_expiry ON mcp_document_downloads (expires_at);
CREATE INDEX mcp_document_downloads_by_member
    ON mcp_document_downloads (household_id, member_id, expires_at);
CREATE INDEX mcp_document_downloads_by_document
    ON mcp_document_downloads (household_id, document_id);
