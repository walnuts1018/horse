ALTER TABLE shared_deposits ADD COLUMN description text
    CHECK (description IS NULL OR char_length(description) BETWEEN 1 AND 200);
