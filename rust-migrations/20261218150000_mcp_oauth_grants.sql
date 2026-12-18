CREATE TABLE mcp_oauth_grants (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    issuer text NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 512),
    subject text NOT NULL CHECK (octet_length(subject) BETWEEN 1 AND 512),
    client_id text NOT NULL CHECK (octet_length(client_id) BETWEEN 1 AND 512),
    owner_member_id uuid NOT NULL,
    can_read boolean NOT NULL,
    can_write_pending boolean NOT NULL,
    can_write_document boolean NOT NULL,
    granted_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz,
    UNIQUE (issuer, subject, client_id, household_id),
    FOREIGN KEY (household_id, owner_member_id)
        REFERENCES household_members (household_id, member_id) ON DELETE CASCADE,
    CHECK (can_read OR can_write_pending OR can_write_document)
);

CREATE INDEX idx_mcp_oauth_grants_household_owner_active
    ON mcp_oauth_grants (household_id, owner_member_id)
    WHERE revoked_at IS NULL;

CREATE FUNCTION revoke_mcp_oauth_grants_for_former_owner() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    UPDATE mcp_oauth_grants
       SET revoked_at = clock_timestamp()
     WHERE household_id = NEW.household_id
       AND owner_member_id = NEW.member_id
       AND revoked_at IS NULL;
    RETURN NEW;
END;
$$;

CREATE TRIGGER revoke_mcp_oauth_grants_for_former_owner
    AFTER UPDATE OF role, left_at ON household_members
    FOR EACH ROW
    WHEN (
        OLD.role = 'OWNER' AND OLD.left_at IS NULL
        AND (NEW.role <> 'OWNER' OR NEW.left_at IS NOT NULL)
    )
    EXECUTE FUNCTION revoke_mcp_oauth_grants_for_former_owner();
