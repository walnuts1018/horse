INSERT INTO pools (id,household_id,name,kind) VALUES
    ('00000000-0000-0000-0000-000000000091','00000000-0000-0000-0000-000000000001','Review allocation','PERSONAL'),
    ('00000000-0000-0000-0000-000000000092','00000000-0000-0000-0000-000000000001','Review payment','PERSONAL');
INSERT INTO pool_funding_rules (household_id,pool_id,version,owner_member_id,created_by)
VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000091',1,
    '00000000-0000-0000-0000-000000000003','00000000-0000-0000-0000-000000000002'),
       ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000092',1,
    '00000000-0000-0000-0000-000000000002','00000000-0000-0000-0000-000000000002');
INSERT INTO pool_funding_shares (household_id,pool_id,version,member_id,weight)
SELECT household_id,pool_id,version,owner_member_id,1 FROM pool_funding_rules;
UPDATE accounts SET pool_id='00000000-0000-0000-0000-000000000092'
WHERE id='00000000-0000-0000-0000-000000000041';
INSERT INTO purchase_items (id,household_id,purchase_id,name,amount_yen)
VALUES ('00000000-0000-0000-0000-000000000093','00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000004','Legacy item',2000);
INSERT INTO purchase_allocations (household_id,purchase_id,item_id,pool_id,amount_yen,weight,rule_version)
VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000004',
    '00000000-0000-0000-0000-000000000093','00000000-0000-0000-0000-000000000091',2000,1,1);
INSERT INTO purchase_member_burdens (household_id,purchase_id,item_id,pool_id,member_id,
    amount_yen,funding_rule_version,funding_weight)
SELECT household_id,purchase_id,item_id,pool_id,'00000000-0000-0000-0000-000000000003',amount_yen,1,1
FROM purchase_allocations;
INSERT INTO purchase_payments (household_id,purchase_id,line_no,account_id,amount_yen)
VALUES ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000004',
    1,'00000000-0000-0000-0000-000000000041',2000);
INSERT INTO purchase_payment_funding_snapshots (household_id,purchase_id,payment_line_no,account_id,
    pool_id,member_id,funding_rule_version,funding_weight)
SELECT household_id,purchase_id,line_no,account_id,'00000000-0000-0000-0000-000000000092',
    '00000000-0000-0000-0000-000000000002',1,1 FROM purchase_payments;
INSERT INTO source_observations (id,household_id,source_document_id,source_hash,source_kind,transaction_kind,
    source_reference,merchant,occurred_at,amount_yen,raw_observation)
VALUES ('00000000-0000-0000-0000-000000000076','00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000063',repeat('e',64),'bank','REFUND','row:2','Market',
    '2026-10-18T01:00:00Z',-300,'{"kind":"REFUND","amount":-300,"merchant":"Market",
    "occurredAt":"2026-10-18T01:00:00Z","sourceReference":"row:2","region":{"page":1,"x":1}}');
