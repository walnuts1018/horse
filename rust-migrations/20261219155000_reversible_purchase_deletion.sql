ALTER TABLE purchases
    DROP CONSTRAINT purchases_review_status_check,
    ADD CONSTRAINT purchases_review_status_check
        CHECK (review_status IN ('pending', 'confirmed', 'rejected') OR (review_status = 'deleted' AND status = 'DRAFT'));
