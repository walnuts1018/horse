ALTER TABLE categories
    DROP CONSTRAINT categories_chart_color_check,
    ADD CONSTRAINT categories_chart_color_check CHECK (chart_color BETWEEN 0 AND 17);
