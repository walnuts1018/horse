INSERT INTO households (id, name) VALUES ('00000000-0000-0000-0000-000000000001','Test');
INSERT INTO members (id, oidc_subject, display_name)
VALUES ('00000000-0000-0000-0000-000000000002','owner','Owner'),
       ('00000000-0000-0000-0000-000000000003','member','Member');
INSERT INTO household_members (household_id, member_id, role)
SELECT h.id, m.id, CASE WHEN m.display_name = 'Owner' THEN 'OWNER' ELSE 'MEMBER' END
FROM households h CROSS JOIN members m;
INSERT INTO purchases (id, household_id, created_by, occurred_at, merchant, status,
                       allocation_rule_version, review_status, confirmed_by_member_id, confirmed_at)
SELECT v.id::uuid, h.id, m.id, '2026-01-10T01:00:00Z', 'Shop', 'POSTED', 0, 'confirmed', m.id, '2026-01-10T02:00:00Z'
FROM (VALUES ('00000000-0000-0000-0000-000000000004'), ('00000000-0000-0000-0000-000000000005')) AS v(id)
CROSS JOIN households h CROSS JOIN members m WHERE m.display_name = 'Owner';
INSERT INTO categories (id, household_id, name)
SELECT '00000000-0000-0000-0000-000000000007', id, 'Food' FROM households;
INSERT INTO purchase_items (id, household_id, purchase_id, name, amount_yen, category_id)
SELECT item::uuid, p.household_id, p.id, line, amount, '00000000-0000-0000-0000-000000000007'
FROM (VALUES ('00000000-0000-0000-0000-000000000014','00000000-0000-0000-0000-000000000004','Meal',900),
             ('00000000-0000-0000-0000-000000000015','00000000-0000-0000-0000-000000000004','Discount',-100),
             ('00000000-0000-0000-0000-000000000016','00000000-0000-0000-0000-000000000005','Other meal',40))
    AS v(item,purchase,line,amount) JOIN purchases p ON p.id = v.purchase::uuid;
INSERT INTO purchase_payers (purchase_id, household_id, kind)
SELECT id, household_id, 'SHARED' FROM purchases;
INSERT INTO purchase_item_member_allocations (household_id, purchase_id, item_id, member_id, weight, amount_yen)
SELECT i.household_id, i.purchase_id, i.id, m.id, v.weight, v.yen
FROM (VALUES ('Meal','Owner',2,600), ('Meal','Member',1,300),
             ('Discount','Owner',1,-25), ('Discount','Member',3,-75),
             ('Other meal','Owner',1,40)) AS v(item,member,weight,yen)
JOIN purchase_items i ON i.name = v.item JOIN members m ON m.display_name = v.member;
INSERT INTO recorded_purchase_adjustments (id, operation_id, household_id, purchase_id, occurred_at,
                                            payer_kind, amount_delta_yen, reason, created_by)
SELECT '00000000-0000-0000-0000-000000000030','00000000-0000-0000-0000-000000000030',
       household_id,id,occurred_at,'SHARED',1,'Whole purchase adjustment',created_by
FROM purchases WHERE id = '00000000-0000-0000-0000-000000000005';
INSERT INTO recorded_purchase_adjustment_member_deltas (household_id, adjustment_id, member_id, amount_delta_yen)
SELECT household_id,id,created_by,amount_delta_yen FROM recorded_purchase_adjustments;
INSERT INTO source_documents (id, household_id, sha256, object_key, mime_type, source_kind, created_by)
SELECT '00000000-0000-0000-0000-000000000040',household_id,repeat('a',64),'receipt.jpg','image/jpeg','receipt',created_by
FROM purchases WHERE id = '00000000-0000-0000-0000-000000000004';
INSERT INTO evidence_links (id, household_id, source_document_id, entity_kind, entity_id, item_id, created_by)
SELECT '00000000-0000-0000-0000-000000000041',household_id,id,'purchase',
       '00000000-0000-0000-0000-000000000004','00000000-0000-0000-0000-000000000015',created_by
FROM source_documents;
