INSERT INTO households (id,name) VALUES ('00000000-0000-0000-0000-000000000001','Reconciliation');
INSERT INTO members (id,oidc_subject,display_name) VALUES
    ('00000000-0000-0000-0000-000000000002','reconciliation-owner','Owner'),
    ('00000000-0000-0000-0000-000000000003','reconciliation-member','Member');
INSERT INTO household_members (household_id,member_id,role) VALUES
    ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000002','OWNER'),
    ('00000000-0000-0000-0000-000000000001','00000000-0000-0000-0000-000000000003','MEMBER');
INSERT INTO accounting_periods (household_id,period_start,status)
VALUES ('00000000-0000-0000-0000-000000000001','2026-10-01','OPEN');
INSERT INTO purchases (id,household_id,occurred_at,merchant,status,allocation_rule_version,created_by,review_status,confirmed_by_member_id,confirmed_at)
VALUES ('00000000-0000-0000-0000-000000000004','00000000-0000-0000-0000-000000000001',
    '2026-10-15T01:00:00Z','Market','POSTED',0,'00000000-0000-0000-0000-000000000002',
    'confirmed','00000000-0000-0000-0000-000000000002','2026-10-15T02:00:00Z');

INSERT INTO journals (id,household_id,source_kind,source_id,occurred_at,created_by,idempotency_key)
SELECT (CASE WHEN suffix = '23' THEN 'f0000000-0000-4000-8000-000000000023'
             ELSE '00000000-0000-0000-0000-0000000000' || suffix END)::uuid,
    '00000000-0000-0000-0000-000000000001', kind, ('00000000-0000-0000-0000-0000000000' || target)::uuid,
    occurred_at::timestamptz,'00000000-0000-0000-0000-000000000002','reconcile-' || suffix
FROM (VALUES ('21','CORRECTION','05','2026-10-17T01:00:00Z'),
             ('22','TRANSFER','31','2026-10-17T03:00:00Z'),
             ('23','TRANSFER','32','2026-10-17T05:00:00Z')) j(suffix,kind,target,occurred_at);
INSERT INTO purchase_corrections (id,household_id,purchase_id,amount_delta_yen,reason,effective_period_start,journal_id,created_by)
VALUES ('00000000-0000-0000-0000-000000000005','00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000004',-500,'Matching refund','2026-10-01',
    '00000000-0000-0000-0000-000000000021','00000000-0000-0000-0000-000000000002');

INSERT INTO accounts (id,household_id,name,kind) VALUES
    ('00000000-0000-0000-0000-000000000041','00000000-0000-0000-0000-000000000001','Source bank','BANK'),
    ('00000000-0000-0000-0000-000000000042','00000000-0000-0000-0000-000000000001','Destination bank','BANK');
INSERT INTO ledger_entries (id,household_id,journal_id,source_kind,source_id,occurred_at,description,amount_yen,from_member_id)
SELECT ('00000000-0000-0000-0000-0000000000' || ledger)::uuid, j.household_id,j.id,
    'TRANSFER',j.source_id,j.occurred_at,'Existing record',amount,j.created_by
FROM journals j JOIN (VALUES ('22','51',700),('23','52',300)) t(suffix,ledger,amount)
    ON right(j.id::text,2) = suffix;
INSERT INTO journal_entries (household_id,journal_id,line_no,account_id,debit_yen,credit_yen)
SELECT j.household_id,j.id,line,('00000000-0000-0000-0000-0000000000' || account)::uuid,d,c
FROM journals j JOIN (VALUES ('22',1,'41',0,700),('22',2,'42',700,0),
                              ('23',1,'42',0,300),('23',2,'41',300,0)) t(suffix,line,account,d,c)
    ON right(j.id::text,2) = suffix;
INSERT INTO transfers (id,household_id,journal_id,from_member_id,to_member_id,kind,
    amount_yen,description,payment_account_id,loan_id,created_by,review_status)
SELECT j.source_id,j.household_id,j.id,('00000000-0000-0000-0000-0000000000' || sender)::uuid,
    ('00000000-0000-0000-0000-0000000000' || receiver)::uuid, kind, amount,'Existing record',
    ('00000000-0000-0000-0000-0000000000' || payment)::uuid,
    ('00000000-0000-0000-0000-0000000000' || loan)::uuid,j.created_by,'confirmed'
FROM journals j JOIN (VALUES ('22','02','03','LOAN',700,'41',NULL),
                              ('23','03','02','REPAYMENT',300,'42','31'))
    t(suffix,sender,receiver,kind,amount,payment,loan) ON right(j.id::text,2) = suffix
ORDER BY j.occurred_at;

INSERT INTO source_documents (id,household_id,sha256,object_key,mime_type,source_kind,original_filename,created_by)
SELECT ('00000000-0000-0000-0000-0000000000' || suffix)::uuid,
    '00000000-0000-0000-0000-000000000001',repeat(digest,64),'test/statement-'||suffix,
    'application/pdf',kind,'statement-'||suffix||'.pdf','00000000-0000-0000-0000-000000000002'
FROM (VALUES ('61','a','card'),('62','b','bank'),('63','c','bank')) d(suffix,digest,kind);
INSERT INTO source_observations (id,household_id,source_document_id,source_hash,source_kind,transaction_kind,
    source_reference,merchant,occurred_at,amount_yen,raw_observation)
SELECT ('00000000-0000-0000-0000-0000000000' || suffix)::uuid,d.household_id,d.id,repeat('d',64),d.source_kind,
    kind,reference,'Market',occurred_at::timestamptz,amount,
    jsonb_build_object('kind',kind,'amount',amount,'merchant','Market','occurredAt',occurred_at,'sourceReference',reference,
                       'region',jsonb_build_object('page',1,'x',1,'y',1,'width',10,'height',5))
FROM source_documents d JOIN (VALUES
    ('61','71','REFUND','row:1','2026-10-17T01:00:00Z',-500),
    ('62','72','REFUND','row:1','2026-10-17T01:00:00Z',-500),
    ('62','73','LOAN','row:2','2026-10-17T03:00:00Z',-700),
    ('62','74','REPAYMENT','row:3','2026-10-17T05:00:00Z',300),
    ('63','75','REFUND','row:1','2026-10-17T01:00:00Z',-500)
) o(document,suffix,kind,reference,occurred_at,amount) ON right(d.id::text,2) = document;
INSERT INTO source_confirmations (id,household_id,source_document_id,source_reference,entity_kind,entity_id,status,idempotency_key,changed_by)
VALUES ('00000000-0000-0000-0000-000000000081','00000000-0000-0000-0000-000000000001',
    '00000000-0000-0000-0000-000000000061','row:1','purchase_correction',
    '00000000-0000-0000-0000-000000000005','confirmed','original-correction',
    '00000000-0000-0000-0000-000000000002');
INSERT INTO evidence_links (id,household_id,source_document_id,source_reference,entity_kind,entity_id,observation,created_by)
SELECT '00000000-0000-0000-0000-000000000082',o.household_id,o.source_document_id,o.source_reference,'purchase_correction',
    '00000000-0000-0000-0000-000000000005',jsonb_build_object('statement',o.raw_observation),
    '00000000-0000-0000-0000-000000000002'
FROM source_observations o WHERE o.id = '00000000-0000-0000-0000-000000000071';
