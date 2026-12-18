CREATE TABLE mcp_oauth_pairing_owners (
    issuer text NOT NULL,
    subject text NOT NULL,
    member_id uuid REFERENCES members(id) ON DELETE SET NULL,
    PRIMARY KEY (issuer, subject),
    CHECK (octet_length(issuer) BETWEEN 1 AND 512),
    CHECK (octet_length(subject) BETWEEN 1 AND 512)
);

INSERT INTO mcp_oauth_pairing_owners (issuer, subject, member_id)
SELECT issuer, subject, member_id FROM mcp_oauth_subject_links;

CREATE TABLE mcp_oauth_pairings (
    issuer text NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 512),
    member_id uuid NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    session_hash bytea NOT NULL REFERENCES oidc_sessions(token_hash) ON DELETE CASCADE,
    id uuid NOT NULL UNIQUE,
    code_hash bytea UNIQUE CHECK (octet_length(code_hash) = 32),
    expires_at timestamptz NOT NULL,
    subject text CHECK (octet_length(subject) BETWEEN 1 AND 512),
    client_id text CHECK (octet_length(client_id) BETWEEN 1 AND 512),
    PRIMARY KEY (issuer, member_id),
    CHECK (
        (code_hash IS NOT NULL AND subject IS NULL AND client_id IS NULL)
        OR (code_hash IS NULL AND subject IS NOT NULL AND client_id IS NOT NULL)
    )
);

CREATE INDEX mcp_oauth_pairings_session_idx ON mcp_oauth_pairings(session_hash);

