ALTER TABLE categories
    DROP CONSTRAINT categories_household_id_parent_id_name_key,
    DROP CONSTRAINT categories_household_id_parent_id_fkey;

-- 会計やグラフの設定はカテゴリIDで参照するため、同名でも統合せず、表示名だけで区別できるようにする。
DO $$
DECLARE
    duplicate_category record;
    context_name text;
    suffix text;
    candidate text;
    number integer;
BEGIN
    FOR duplicate_category IN
        SELECT category.id, category.household_id, category.name, parent.name AS parent_name
        FROM categories AS category
        JOIN (
            SELECT household_id, name
            FROM categories
            GROUP BY household_id, name
            HAVING count(*) > 1
        ) AS duplicates USING (household_id, name)
        LEFT JOIN categories AS parent
            ON parent.household_id = category.household_id AND parent.id = category.parent_id
        ORDER BY category.household_id, category.name, category.created_at, category.id
    LOOP
        context_name := nullif(left(duplicate_category.parent_name, 40), '');
        number := 1;
        LOOP
            suffix := CASE
                WHEN context_name IS NULL THEN '（' || number || '）'
                WHEN number = 1 THEN '（' || context_name || '）'
                ELSE '（' || context_name || '・' || number || '）'
            END;
            candidate := CASE
                WHEN char_length(duplicate_category.name) + char_length(suffix) <= 120
                    THEN duplicate_category.name || suffix
                ELSE left(duplicate_category.name, 119 - char_length(suffix)) || '…' || suffix
            END;
            EXIT WHEN NOT EXISTS (
                SELECT 1 FROM categories AS category
                WHERE category.household_id = duplicate_category.household_id
                    AND category.name = candidate
            );
            number := number + 1;
        END LOOP;
        UPDATE categories SET name = candidate WHERE id = duplicate_category.id;
    END LOOP;
END
$$;

UPDATE categories SET parent_id = NULL WHERE parent_id IS NOT NULL;

-- マイグレーション後も更新前のAPI Podが列を読むため、列は残し、階層を書き戻せないようにする。
ALTER TABLE categories
    ADD CONSTRAINT categories_parent_id_removed CHECK (parent_id IS NULL),
    ADD CONSTRAINT categories_household_name_key UNIQUE (household_id, name);
