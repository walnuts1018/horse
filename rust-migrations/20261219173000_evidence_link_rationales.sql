ALTER TABLE evidence_links ADD CONSTRAINT evidence_links_household_id_unique UNIQUE (household_id, id);

CREATE TABLE evidence_link_rationale_revisions (
    household_id uuid NOT NULL,
    link_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    text text NOT NULL CHECK (char_length(text) <= 2000),
    edited_by_member_id uuid NOT NULL,
    edited_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (household_id, link_id, revision),
    FOREIGN KEY (household_id, link_id) REFERENCES evidence_links(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, edited_by_member_id) REFERENCES household_members(household_id, member_id)
);
