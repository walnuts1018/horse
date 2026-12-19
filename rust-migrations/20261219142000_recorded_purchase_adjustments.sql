CREATE TABLE recorded_purchase_adjustments (
    id uuid PRIMARY KEY,
    operation_id uuid NOT NULL,
    household_id uuid NOT NULL,
    purchase_id uuid NOT NULL,
    occurred_at timestamptz NOT NULL,
    payer_kind text NOT NULL CHECK (payer_kind IN ('MEMBER', 'SHARED')),
    payer_member_id uuid,
    amount_delta_yen bigint NOT NULL CHECK (
        amount_delta_yen <> 0 AND amount_delta_yen BETWEEN -1000000000000 AND 1000000000000
    ),
    reason text NOT NULL CHECK (length(reason) BETWEEN 1 AND 500),
    created_by uuid NOT NULL,
    UNIQUE (household_id, id),
    FOREIGN KEY (household_id, purchase_id) REFERENCES purchases(household_id, id),
    FOREIGN KEY (household_id, payer_member_id) REFERENCES household_members(household_id, member_id),
    FOREIGN KEY (household_id, created_by) REFERENCES household_members(household_id, member_id),
    CHECK ((payer_kind = 'MEMBER') = (payer_member_id IS NOT NULL))
);

CREATE INDEX recorded_purchase_adjustments_period_idx
    ON recorded_purchase_adjustments (household_id, occurred_at, id);
CREATE INDEX recorded_purchase_adjustments_purchase_idx
    ON recorded_purchase_adjustments (household_id, purchase_id, id);

CREATE TABLE recorded_purchase_adjustment_member_deltas (
    household_id uuid NOT NULL,
    adjustment_id uuid NOT NULL,
    member_id uuid NOT NULL,
    amount_delta_yen bigint NOT NULL CHECK (
        amount_delta_yen <> 0 AND amount_delta_yen BETWEEN -1000000000000 AND 1000000000000
    ),
    PRIMARY KEY (household_id, adjustment_id, member_id),
    FOREIGN KEY (household_id, adjustment_id)
        REFERENCES recorded_purchase_adjustments(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, member_id) REFERENCES household_members(household_id, member_id)
);
