INSERT INTO households(id, name) VALUES
    ('00000000-0000-0000-0000-000000000001', 'Household'),
    ('00000000-0000-0000-0000-000000000002', 'Unrelated');
INSERT INTO members(id, oidc_subject, display_name) VALUES
    ('00000000-0000-0000-0000-000000000010', 'first', 'First'),
    ('00000000-0000-0000-0000-000000000011', 'second', 'Second'),
    ('00000000-0000-0000-0000-000000000012', 'outsider', 'Outsider');
INSERT INTO household_members(household_id, member_id) VALUES
    ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000010'),
    ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011'),
    ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000012');
INSERT INTO pools(id, household_id, name, kind) VALUES
    ('00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000001', 'Shared', 'SHARED'),
    ('00000000-0000-0000-0000-000000000031', '00000000-0000-0000-0000-000000000001', 'Personal', 'PERSONAL');
INSERT INTO journals(id, household_id, source_kind, source_id, occurred_at, created_by, idempotency_key)
SELECT format('00000000-0000-0000-0000-0000000000%s', suffix)::uuid,
       '00000000-0000-0000-0000-000000000001', kind,
       format('00000000-0000-0000-0000-0000000000%s', id_suffix)::uuid, occurred_at::timestamptz,
       '00000000-0000-0000-0000-000000000010', 'entry-' || suffix
FROM (VALUES
    ('41', 'FUNDING', '21', '2026-11-10T15:00:00.123456Z'),
    ('42', 'FUNDING', '22', '2026-12-07T01:00:00Z'),
    ('43', 'TRANSFER', '23', '2026-12-01T00:00:00Z'),
    ('44', 'TRANSFER', '24', '2026-11-04T00:00:00Z'),
    ('45', 'TRANSFER', '25', '2026-12-02T00:00:00Z'),
    ('46', 'TRANSFER', '26', '2026-12-04T00:00:00Z'),
    ('47', 'TRANSFER', '27', '2026-12-08T00:00:00Z'),
    ('48', 'PURCHASE', '28', '2026-12-09T00:00:00Z')
) data(suffix, kind, id_suffix, occurred_at);
INSERT INTO ledger_entries(id, household_id, journal_id, source_kind, source_id, occurred_at,
                           description, amount_yen, from_member_id, pool_id)
SELECT journal.source_id, journal.household_id, journal.id, journal.source_kind, journal.source_id,
       journal.occurred_at, 'Legacy record', 1000, journal.created_by,
       CASE WHEN journal.id::text LIKE '%41' THEN '00000000-0000-0000-0000-000000000030'::uuid
            WHEN journal.id::text LIKE '%42' THEN '00000000-0000-0000-0000-000000000031'::uuid END
FROM journals journal;
INSERT INTO shared_deposits(id, household_id, member_id, created_by_member_id, amount_yen, occurred_at, idempotency_key)
VALUES ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000001',
        '00000000-0000-0000-0000-000000000010', '00000000-0000-0000-0000-000000000010',
        2000, '2026-11-10T15:00:00.123456Z', 'direct-deposit'),
       ('00000000-0000-0000-0000-000000000029', '00000000-0000-0000-0000-000000000002',
        '00000000-0000-0000-0000-000000000012', '00000000-0000-0000-0000-000000000012',
        3000, '2026-12-10T01:00:00Z', 'private-deposit');
INSERT INTO shared_deposit_revisions(household_id, deposit_id, revision, state, member_id,
                                    amount_yen, occurred_at, description, reason, recorded_by_member_id, idempotency_key)
VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000021', 2, 'active',
        '00000000-0000-0000-0000-000000000011', 2500, '2026-11-10T15:00:00.123456Z', 'Latest deposit',
        'Correct amount and sender', '00000000-0000-0000-0000-000000000010', 'edit-deposit');
INSERT INTO transfers(id, household_id, journal_id, from_member_id, to_member_id, kind, amount_yen,
                      description, loan_id, created_by, review_status)
SELECT journal.source_id, journal.household_id, journal.id, journal.created_by,
       '00000000-0000-0000-0000-000000000011', kind, 1500, 'Original transfer',
       CASE WHEN kind = 'REPAYMENT' THEN '00000000-0000-0000-0000-000000000024'::uuid END,
       journal.created_by, status
FROM journals journal
JOIN (VALUES ('43', 'GIFT', 'confirmed'), ('44', 'LOAN', 'confirmed'),
             ('45', 'REPAYMENT', 'confirmed'), ('46', 'GIFT', 'confirmed'),
             ('47', 'ADVANCE', 'pending')) data(suffix, kind, status)
  ON right(journal.id::text, 2) = data.suffix
ORDER BY journal.occurred_at;
INSERT INTO personal_transfer_revisions(household_id, transfer_id, revision, state, kind,
    from_member_id, to_member_id, amount_yen, occurred_at, description, reason, recorded_by_member_id, idempotency_key)
VALUES ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000023', 2, 'active',
        'ADVANCE', '00000000-0000-0000-0000-000000000011', '00000000-0000-0000-0000-000000000010',
        1700, '2026-12-03T00:00:00Z', 'Latest settlement', 'Use as settlement',
        '00000000-0000-0000-0000-000000000010', 'edit-transfer'),
       ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000026', 2, 'cancelled',
        'GIFT', '00000000-0000-0000-0000-000000000010', '00000000-0000-0000-0000-000000000011',
        1500, '2026-12-04T00:00:00Z', 'Original transfer', 'Duplicate transfer',
        '00000000-0000-0000-0000-000000000010', 'cancel-transfer');
