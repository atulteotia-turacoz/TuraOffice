-- TuraOffice: a third app, TuraExcel (`turaexcel`). The checks that limited `apps` to TuraWord and
-- TuraPPT (made unnamed by migration 3) are replaced with ones that allow all three. Existing
-- accounts and invites keep the apps they have; new rows without apps get all three.
DO $$
DECLARE c record;
BEGIN
    FOR c IN
        SELECT conrelid::regclass AS tbl, conname
        FROM pg_constraint
        WHERE contype = 'c'
          AND conrelid IN ('users'::regclass, 'invites'::regclass)
          AND pg_get_constraintdef(oid) LIKE '%apps <@%'
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', c.tbl, c.conname);
    END LOOP;
END
$$;

ALTER TABLE users
    ADD CONSTRAINT users_apps_known CHECK (apps <@ ARRAY['turaword', 'turappt', 'turaexcel']::text[]),
    ALTER COLUMN apps SET DEFAULT ARRAY['turaword', 'turappt', 'turaexcel']::text[];

ALTER TABLE invites
    ADD CONSTRAINT invites_apps_known CHECK (apps <@ ARRAY['turaword', 'turappt', 'turaexcel']::text[]),
    ALTER COLUMN apps SET DEFAULT ARRAY['turaword', 'turappt', 'turaexcel']::text[];
