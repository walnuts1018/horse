-- 明細単位のレビューは行っておらず、確定・却下は purchases.review_status だけを更新している。
-- purchase_items.review_status は作成時の 'pending' のまま残り実態と乖離するため削除する。
ALTER TABLE purchase_items
    DROP COLUMN review_status;
