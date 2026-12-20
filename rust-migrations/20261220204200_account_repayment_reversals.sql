ALTER TABLE journals
    DROP CONSTRAINT journals_source_kind_values_check,
    ADD CONSTRAINT journals_source_kind_values_check CHECK (source_kind IN (
        'ACCOUNT_INCOME', 'ACCOUNT_MOVEMENT', 'ACCOUNT_OPENING_BALANCE',
        'CORRECTION', 'FUNDING', 'PURCHASE', 'PURCHASE_REVIEW_REJECTION',
        'REPAYMENT_CANCELLATION', 'TRANSFER'
    ));

CREATE OR REPLACE VIEW current_financial_transfers AS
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
           transfer.review_status = 'confirmed'
           AND transfer.settlement_treatment = 'normal'
           AND (transfer.kind = 'REPAYMENT' OR NOT accounts.account_backed)
           AND NOT reconciliation.matched
       ) AS editable,
       transfer.loan_id,
       reconciliation.matched,
       accounts.account_backed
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
CROSS JOIN LATERAL (
    SELECT transfer.payment_account_id IS NOT NULL OR EXISTS (
        SELECT 1 FROM journal_entries line
        WHERE line.household_id = transfer.household_id AND line.journal_id = transfer.journal_id
          AND (line.account_id IS NOT NULL OR line.pool_id IS NOT NULL)
    ) AS account_backed
) accounts
WHERE transfer.kind IN ('GIFT', 'ADVANCE', 'REPAYMENT');
