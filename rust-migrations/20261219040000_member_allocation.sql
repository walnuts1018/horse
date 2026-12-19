CREATE TABLE household_member_allocation_defaults (
    household_id uuid NOT NULL,
    effective_from date NOT NULL,
    version bigint NOT NULL CHECK (version > 0),
    member_id uuid NOT NULL,
    weight integer NOT NULL CHECK (weight > 0),
    PRIMARY KEY (household_id, effective_from, version, member_id),
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id) ON DELETE CASCADE
);

CREATE TABLE purchase_member_allocation_weights (
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    member_id uuid NOT NULL,
    weight integer NOT NULL CHECK (weight > 0),
    PRIMARY KEY (household_id, purchase_id, member_id),
    FOREIGN KEY (household_id, purchase_id) REFERENCES purchases(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id)
);

CREATE TABLE purchase_item_member_allocations (
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    item_id uuid NOT NULL,
    member_id uuid NOT NULL,
    weight integer NOT NULL CHECK (weight > 0),
    amount_yen bigint NOT NULL,
    PRIMARY KEY (household_id, purchase_id, item_id, member_id),
    FOREIGN KEY (household_id, purchase_id, item_id) REFERENCES purchase_items(household_id, purchase_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id)
);
