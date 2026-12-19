CREATE TABLE purchase_payers (
    purchase_id uuid PRIMARY KEY,
    household_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('MEMBER', 'SHARED', 'UNKNOWN')),
    member_id uuid,
    FOREIGN KEY (household_id, purchase_id)
        REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id),
    CHECK ((kind = 'MEMBER') = (member_id IS NOT NULL))
);

CREATE TABLE payment_identifiers (
    id uuid PRIMARY KEY,
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    label text NOT NULL CHECK (length(label) BETWEEN 1 AND 120 AND label = btrim(label)),
    kind text NOT NULL CHECK (kind IN ('MEMBER', 'SHARED', 'UNKNOWN')),
    member_id uuid,
    used_by_member_id uuid,
    FOREIGN KEY (household_id, member_id)
        REFERENCES household_members(household_id, member_id),
    FOREIGN KEY (household_id, used_by_member_id)
        REFERENCES household_members(household_id, member_id),
    CHECK ((kind = 'MEMBER') = (member_id IS NOT NULL))
);

CREATE UNIQUE INDEX payment_identifiers_household_label_idx
    ON payment_identifiers (household_id, lower(label));
