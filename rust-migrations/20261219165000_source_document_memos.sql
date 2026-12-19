CREATE TABLE source_document_memo_revisions (
    household_id uuid NOT NULL,
    document_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 1),
    text text NOT NULL CHECK (char_length(text) BETWEEN 1 AND 16000),
    edited_by_member_id uuid NOT NULL,
    edited_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (household_id, document_id, revision),
    FOREIGN KEY (household_id, document_id) REFERENCES source_documents(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, edited_by_member_id) REFERENCES household_members(household_id, member_id)
);

CREATE VIEW source_document_memos AS
SELECT d.household_id, d.id AS document_id, d.created_by, d.metadata->'source'->>'kind' AS kind,
       CASE WHEN d.metadata->'source'->>'kind' = 'personal_statement' THEN 4000 ELSE 16000 END AS max_length,
       COALESCE(latest.revision, 1) AS revision,
       COALESCE(latest.text, d.metadata->>'inlineText') AS text
FROM source_documents d
LEFT JOIN LATERAL (
    SELECT revision, text FROM source_document_memo_revisions r
    WHERE r.household_id = d.household_id AND r.document_id = d.id
    ORDER BY r.revision DESC LIMIT 1
) latest ON true
WHERE starts_with(d.object_key, 'inline:') AND d.mime_type = 'text/plain'
  AND d.metadata->'source'->>'kind' IN ('text', 'personal_statement')
  AND jsonb_typeof(d.metadata->'inlineText') = 'string';
