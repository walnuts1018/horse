CREATE TABLE mcp_document_deletion_previews (
    preview_digest text PRIMARY KEY CHECK (preview_digest ~ '^[0-9a-f]{64}$'),
    household_id uuid NOT NULL,
    member_id uuid NOT NULL,
    membership_joined_at timestamptz NOT NULL,
    document_id uuid NOT NULL,
    fingerprint text NOT NULL CHECK (fingerprint ~ '^[0-9a-f]{64}$'),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, document_id)
        REFERENCES source_documents(household_id, id) ON DELETE CASCADE
);

CREATE INDEX mcp_document_deletion_previews_by_expiry
    ON mcp_document_deletion_previews (expires_at);
CREATE INDEX mcp_document_deletion_previews_by_member
    ON mcp_document_deletion_previews (household_id, member_id, expires_at);
CREATE INDEX mcp_document_deletion_previews_by_document
    ON mcp_document_deletion_previews (household_id, document_id);
