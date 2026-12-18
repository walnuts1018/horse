DELETE FROM mcp_oauth_grants g
WHERE NOT EXISTS (
    SELECT 1 FROM mcp_oauth_subject_links l
    WHERE l.issuer = g.issuer AND l.subject = g.subject AND l.member_id = g.owner_member_id
);
ALTER TABLE mcp_oauth_grants VALIDATE CONSTRAINT mcp_oauth_grants_subject_link_fkey;

CREATE TABLE mcp_oauth_link_attempts (
    member_id uuid PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
    session_hash bytea NOT NULL REFERENCES oidc_sessions(token_hash) ON DELETE CASCADE,
    state_hash bytea NOT NULL UNIQUE CHECK (octet_length(state_hash) = 32),
    household_id uuid NOT NULL,
    verifier text NOT NULL CHECK (octet_length(verifier) BETWEEN 43 AND 128),
    expires_at timestamptz NOT NULL,
    claimed_at timestamptz
);

CREATE INDEX mcp_oauth_link_attempts_session_idx ON mcp_oauth_link_attempts(session_hash);
