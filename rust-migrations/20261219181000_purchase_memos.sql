CREATE TABLE purchase_memo_revisions (
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    text text NOT NULL CHECK (char_length(text) <= 16000),
    edited_by_member_id uuid NOT NULL,
    edited_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (household_id, purchase_id, revision),
    FOREIGN KEY (household_id, purchase_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, edited_by_member_id)
        REFERENCES household_members(household_id, member_id)
);
