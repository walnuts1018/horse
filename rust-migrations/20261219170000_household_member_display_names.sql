ALTER TABLE household_members
    ADD COLUMN display_name_override text
        CHECK (display_name_override = btrim(display_name_override)
           AND char_length(display_name_override) BETWEEN 1 AND 120);
