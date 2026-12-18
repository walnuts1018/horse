CREATE TABLE mcp_oauth_observed_clients (
    issuer text NOT NULL,
    subject text NOT NULL,
    client_id text NOT NULL CHECK (octet_length(client_id) BETWEEN 1 AND 512),
    last_seen_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (issuer, subject, client_id),
    FOREIGN KEY (issuer, subject)
        REFERENCES mcp_oauth_subject_links (issuer, subject) ON DELETE CASCADE
);
