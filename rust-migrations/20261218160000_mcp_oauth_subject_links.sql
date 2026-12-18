CREATE TABLE mcp_oauth_subject_links (
    issuer text NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 512),
    subject text NOT NULL CHECK (octet_length(subject) BETWEEN 1 AND 512),
    member_id uuid NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    PRIMARY KEY (issuer, subject),
    UNIQUE (issuer, member_id),
    UNIQUE (issuer, subject, member_id)
);

ALTER TABLE mcp_oauth_grants
    ADD CONSTRAINT mcp_oauth_grants_subject_link_fkey
    FOREIGN KEY (issuer, subject, owner_member_id)
    REFERENCES mcp_oauth_subject_links (issuer, subject, member_id)
    ON DELETE CASCADE NOT VALID;
