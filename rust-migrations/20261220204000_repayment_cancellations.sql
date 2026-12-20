ALTER TABLE personal_transfer_revisions
    DROP CONSTRAINT personal_transfer_revisions_kind_check,
    ADD CONSTRAINT personal_transfer_revisions_kind_check
        CHECK (kind IN ('GIFT', 'ADVANCE', 'REPAYMENT')),
    ADD CONSTRAINT personal_transfer_revisions_repayment_cancel_only
        CHECK (kind <> 'REPAYMENT' OR state = 'cancelled');

CREATE INDEX source_confirmations_active_transfer_idx
    ON source_confirmations (household_id, entity_id)
    WHERE entity_kind = 'transfer' AND status = 'confirmed';

CREATE VIEW current_financial_transfers AS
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
           AND NOT reconciliation.matched
       ) AS editable,
       transfer.loan_id,
       reconciliation.matched
FROM transfers transfer
JOIN journals journal ON journal.household_id = transfer.household_id AND journal.id = transfer.journal_id
LEFT JOIN LATERAL (
    SELECT revision, state, kind, from_member_id, to_member_id, amount_yen, occurred_at, description
    FROM personal_transfer_revisions
    WHERE household_id = transfer.household_id AND transfer_id = transfer.id
    ORDER BY revision DESC
    LIMIT 1
) latest ON true
CROSS JOIN LATERAL (
    SELECT transfer.kind = 'REPAYMENT' AND EXISTS (
        SELECT 1 FROM source_confirmations confirmation
        WHERE confirmation.household_id = transfer.household_id
          AND confirmation.entity_kind = 'transfer'
          AND confirmation.entity_id = transfer.id
          AND confirmation.status = 'confirmed'
    ) AS matched
) reconciliation
WHERE transfer.kind IN ('GIFT', 'ADVANCE', 'REPAYMENT');

CREATE OR REPLACE VIEW current_personal_transfers AS
SELECT household_id, id, original_kind, review_status, settlement_treatment, revision, state, kind,
       from_member_id, to_member_id, amount_yen, occurred_at, description, editable
FROM current_financial_transfers
WHERE original_kind IN ('GIFT', 'ADVANCE');

CREATE OR REPLACE VIEW current_settlement_adjustments AS
SELECT original.household_id, original.period_start, original.member_id, original.source_kind,
       original.source_id, original.amount_yen, original.created_at
FROM settlement_adjustments original
WHERE (original.source_kind <> 'ADVANCE' OR NOT EXISTS (
    SELECT 1 FROM personal_transfer_revisions revision
    WHERE revision.household_id = original.household_id AND revision.transfer_id = original.source_id
))
AND (original.source_kind <> 'REPAYMENT' OR NOT EXISTS (
    SELECT 1 FROM current_financial_transfers repayment
    WHERE repayment.household_id = original.household_id AND repayment.id = original.source_id
      AND repayment.original_kind = 'REPAYMENT' AND repayment.state = 'cancelled'
))
UNION ALL
SELECT effective.household_id, date_trunc('month', effective.occurred_at AT TIME ZONE 'Asia/Tokyo')::date,
       member.member_id, 'ADVANCE'::text, effective.id, member.amount_yen, effective.occurred_at
FROM current_personal_transfers effective
CROSS JOIN LATERAL (
    VALUES (effective.from_member_id, -effective.amount_yen), (effective.to_member_id, effective.amount_yen)
) member(member_id, amount_yen)
WHERE effective.revision > 1 AND effective.state = 'active' AND effective.kind = 'ADVANCE'
  AND effective.review_status = 'confirmed' AND effective.settlement_treatment = 'normal';
