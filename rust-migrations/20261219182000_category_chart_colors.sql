ALTER TABLE categories
    ADD COLUMN chart_color smallint
        CHECK (chart_color BETWEEN 0 AND 5);
