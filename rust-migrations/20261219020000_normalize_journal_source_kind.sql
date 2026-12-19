-- source_kind は大小文字が混在した文字列で保存されており、読み取り側が大小文字を無視した照合をしていた。
-- CHECK制約で正規形だけを許可する前に、既存行を正規形へ揃える。
UPDATE journals
SET source_kind = upper(source_kind)
WHERE source_kind <> upper(source_kind);

UPDATE ledger_entries
SET source_kind = upper(source_kind)
WHERE source_kind <> upper(source_kind);

ALTER TABLE journals
    ADD CONSTRAINT journals_source_kind_values_check
    CHECK (source_kind IN (
        'ACCOUNT_INCOME',
        'ACCOUNT_MOVEMENT',
        'ACCOUNT_OPENING_BALANCE',
        'CORRECTION',
        'FUNDING',
        'PURCHASE',
        'PURCHASE_REVIEW_REJECTION',
        'TRANSFER'
    ));

ALTER TABLE ledger_entries
    ADD CONSTRAINT ledger_entries_source_kind_values_check
    CHECK (source_kind IN (
        'ACCOUNT_INCOME',
        'ACCOUNT_MOVEMENT',
        'ACCOUNT_OPENING_BALANCE',
        'CORRECTION',
        'FUNDING',
        'PURCHASE',
        'PURCHASE_REVIEW_REJECTION',
        'TRANSFER'
    ));
