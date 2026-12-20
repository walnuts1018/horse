INSERT INTO households (id, name) VALUES
    ('00000000-0000-0000-0000-000000000001', 'Example'),
    ('00000000-0000-0000-0000-000000000002', 'Other');
INSERT INTO members (id, oidc_subject, display_name) VALUES
    ('00000000-0000-0000-0000-000000000003', 'audit-member', 'Member'),
    ('00000000-0000-0000-0000-000000000004', 'audit-other', 'Other');
INSERT INTO household_members (household_id, member_id, role) VALUES
    ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000003', 'OWNER'),
    ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000004', 'OWNER');

INSERT INTO categories (id, household_id, name) VALUES
    ('00000000-0000-0000-0000-000000000007', '00000000-0000-0000-0000-000000000001', 'Groceries');

INSERT INTO purchases (id, household_id, occurred_at, merchant, status, revision, allocation_rule_version, created_by,
    date_precision, review_status, created_by_kind, confirmed_by_member_id, confirmed_at)
SELECT p.id::uuid, h.household_id, p.occurred_at::timestamptz, 'Test store',
       CASE WHEN p.review_status = 'confirmed' THEN 'POSTED' ELSE 'DRAFT' END, 1, 0, h.member_id,
       'DATE_TIME', review_status, 'agent', CASE WHEN review_status = 'confirmed' THEN h.member_id END,
       CASE WHEN review_status = 'confirmed' THEN p.occurred_at::timestamptz END
FROM (VALUES
    ('00000000-0000-0000-0000-000000000010', '2025-12-31 15:00Z', 'confirmed', false),
    ('00000000-0000-0000-0000-000000000011', '2026-01-31 15:00Z', 'pending', false),
    ('00000000-0000-0000-0000-000000000012', '2025-12-31 14:59Z', 'confirmed', false),
    ('00000000-0000-0000-0000-000000000013', '2026-01-01 15:00Z', 'deleted', false),
    ('00000000-0000-0000-0000-000000000014', '2026-01-01 15:00Z', 'confirmed', true)
) p(id, occurred_at, review_status, other_household)
JOIN household_members h
    ON h.household_id = CASE WHEN p.other_household THEN '00000000-0000-0000-0000-000000000002'
                             ELSE '00000000-0000-0000-0000-000000000001' END::uuid;

INSERT INTO purchase_payers (household_id, purchase_id, kind, member_id)
SELECT household_id, id, CASE WHEN review_status = 'confirmed' THEN 'MEMBER' ELSE 'UNKNOWN' END,
       CASE WHEN review_status = 'confirmed' THEN created_by END
FROM purchases;

INSERT INTO purchase_items (id, household_id, purchase_id, name, category_id, amount_yen)
SELECT i.id::uuid, p.household_id, p.id, 'Hidden item', i.category_id::uuid, i.amount_yen
FROM (VALUES
    ('00000000-0000-0000-0000-000000000020', '00000000-0000-0000-0000-000000000010', '00000000-0000-0000-0000-000000000007', 1000),
    ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000010', '00000000-0000-0000-0000-000000000007', -100),
    ('00000000-0000-0000-0000-000000000022', '00000000-0000-0000-0000-000000000011', NULL, 120),
    ('00000000-0000-0000-0000-000000000023', '00000000-0000-0000-0000-000000000012', NULL, 700),
    ('00000000-0000-0000-0000-000000000024', '00000000-0000-0000-0000-000000000013', NULL, 700),
    ('00000000-0000-0000-0000-000000000025', '00000000-0000-0000-0000-000000000014', NULL, 700)
) i(id, purchase_id, category_id, amount_yen) JOIN purchases p ON p.id = i.purchase_id::uuid;

INSERT INTO purchase_item_member_allocations (household_id, purchase_id, item_id, member_id, weight, amount_yen)
SELECT i.household_id, i.purchase_id, i.id, p.created_by, 1, i.amount_yen
FROM purchase_items i JOIN purchases p ON p.household_id = i.household_id AND p.id = i.purchase_id
WHERE p.review_status = 'confirmed';

INSERT INTO recorded_purchase_adjustments (id, operation_id, household_id, purchase_id, occurred_at,
    payer_kind, payer_member_id, amount_delta_yen, reason, created_by)
SELECT '00000000-0000-0000-0000-000000000030', '00000000-0000-0000-0000-000000000031',
    household_id, id, '2026-02-01 00:00Z', 'MEMBER', created_by, -20, 'Fixture correction', created_by
FROM purchases WHERE id = '00000000-0000-0000-0000-000000000010';

INSERT INTO recorded_purchase_adjustment_member_deltas (household_id, adjustment_id, member_id, amount_delta_yen)
SELECT household_id, id, created_by, amount_delta_yen FROM recorded_purchase_adjustments;
