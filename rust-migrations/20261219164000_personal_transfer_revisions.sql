CREATE TABLE personal_transfer_revisions (
    household_id uuid NOT NULL,
    transfer_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision >= 2),
    state text NOT NULL CHECK (state IN ('active', 'cancelled')),
    kind text NOT NULL CHECK (kind IN ('GIFT', 'ADVANCE')),
    from_member_id uuid NOT NULL,
    to_member_id uuid NOT NULL,
    amount_yen bigint NOT NULL CHECK (amount_yen BETWEEN 1 AND 1000000000000),
    occurred_at timestamptz NOT NULL,
    description text NOT NULL,
    reason text NOT NULL CHECK (length(reason) BETWEEN 1 AND 200),
    recorded_by_member_id uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    idempotency_key text NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 200),
    PRIMARY KEY (household_id, transfer_id, revision),
    UNIQUE (household_id, idempotency_key),
    CHECK (from_member_id <> to_member_id),
    FOREIGN KEY (household_id, transfer_id) REFERENCES transfers(household_id, id) ON DELETE CASCADE,
    FOREIGN KEY (household_id, from_member_id) REFERENCES household_members(household_id, member_id),
    FOREIGN KEY (household_id, to_member_id) REFERENCES household_members(household_id, member_id),
    FOREIGN KEY (household_id, recorded_by_member_id) REFERENCES household_members(household_id, member_id)
);

CREATE VIEW current_personal_transfers AS
SELECT transfer.household_id, transfer.id, transfer.kind AS original_kind,
       transfer.review_status, transfer.settlement_treatment,
       COALESCE(latest.revision, 1) AS revision,
       COALESCE(latest.state, 'active') AS state,
       COALESCE(latest.kind, transfer.kind) AS kind,
       COALESCE(latest.from_member_id, transfer.from_member_id) AS from_member_id,
       COALESCE(latest.to_member_id, transfer.to_member_id) AS to_member_id,
       COALESCE(latest.amount_yen, transfer.amount_yen) AS amount_yen,
       COALESCE(latest.occurred_at, journal.occurred_at) AS occurred_at,
       COALESCE(latest.description, transfer.description) AS description,
       (
           transfer.payment_account_id IS NULL
           AND transfer.review_status = 'confirmed'
           AND transfer.settlement_treatment = 'normal'
           AND NOT EXISTS (
               SELECT 1 FROM journal_entries line
               WHERE line.household_id = transfer.household_id AND line.journal_id = transfer.journal_id
                 AND (line.account_id IS NOT NULL OR line.pool_id IS NOT NULL)
           )
       ) AS editable
FROM transfers transfer
JOIN journals journal ON journal.household_id = transfer.household_id AND journal.id = transfer.journal_id
LEFT JOIN LATERAL (
    SELECT revision, state, kind, from_member_id, to_member_id, amount_yen, occurred_at, description
    FROM personal_transfer_revisions
    WHERE household_id = transfer.household_id AND transfer_id = transfer.id
    ORDER BY revision DESC
    LIMIT 1
) latest ON true
WHERE transfer.kind IN ('GIFT', 'ADVANCE');

CREATE VIEW current_settlement_adjustments AS
SELECT original.household_id, original.period_start, original.member_id, original.source_kind,
       original.source_id, original.amount_yen, original.created_at
FROM settlement_adjustments original
WHERE original.source_kind <> 'ADVANCE' OR NOT EXISTS (
    SELECT 1 FROM personal_transfer_revisions revision
    WHERE revision.household_id = original.household_id AND revision.transfer_id = original.source_id
)
UNION ALL
SELECT effective.household_id, date_trunc('month', effective.occurred_at AT TIME ZONE 'Asia/Tokyo')::date,
       member.member_id, 'ADVANCE'::text, effective.id, member.amount_yen, effective.occurred_at
FROM current_personal_transfers effective
CROSS JOIN LATERAL (
    VALUES (effective.from_member_id, -effective.amount_yen), (effective.to_member_id, effective.amount_yen)
) member(member_id, amount_yen)
WHERE effective.revision > 1 AND effective.state = 'active' AND effective.kind = 'ADVANCE'
  AND effective.review_status = 'confirmed' AND effective.settlement_treatment = 'normal';
