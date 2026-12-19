CREATE TABLE merchant_aliases (
    household_id uuid NOT NULL REFERENCES households(id) ON DELETE CASCADE,
    alias_name text NOT NULL CHECK (char_length(alias_name) BETWEEN 1 AND 200),
    display_name text NOT NULL CHECK (char_length(display_name) BETWEEN 1 AND 200),
    PRIMARY KEY (household_id, alias_name),
    CHECK (alias_name <> display_name)
);

CREATE INDEX merchant_aliases_by_display
    ON merchant_aliases (household_id, display_name);

CREATE FUNCTION merchant_reporting_name(target_household uuid, original_name text)
RETURNS text
LANGUAGE sql
STABLE PARALLEL SAFE
RETURN COALESCE(
    (SELECT a.display_name FROM merchant_aliases a
     WHERE a.household_id = target_household AND a.alias_name = btrim(original_name, ' 　')),
    (SELECT a.display_name FROM merchant_aliases a
     WHERE a.household_id = target_household AND a.display_name = btrim(original_name, ' 　')
     LIMIT 1),
    original_name
);

CREATE FUNCTION merchant_matches_search(target_household uuid, original_name text, search_pattern text)
RETURNS boolean
LANGUAGE sql
STABLE PARALLEL SAFE
RETURN original_name ILIKE search_pattern OR EXISTS (
    SELECT 1 FROM merchant_aliases a
    WHERE a.household_id = target_household
      AND a.display_name = merchant_reporting_name(target_household, original_name)
      AND (a.alias_name ILIKE search_pattern OR a.display_name ILIKE search_pattern)
);
