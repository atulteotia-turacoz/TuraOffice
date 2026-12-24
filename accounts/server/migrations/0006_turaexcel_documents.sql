-- Shared documents for TuraExcel (`turaexcel`, `.xlsx`): the check on documents.app made by
-- migration 5 (unnamed, so found by its definition) is replaced with a named one that allows all
-- three apps. Existing documents are unchanged.
DO $$
DECLARE c record;
BEGIN
    FOR c IN
        SELECT conname
        FROM pg_constraint
        WHERE contype = 'c'
          AND conrelid = 'documents'::regclass
          AND pg_get_constraintdef(oid) LIKE '%app%turaword%'
    LOOP
        EXECUTE format('ALTER TABLE documents DROP CONSTRAINT %I', c.conname);
    END LOOP;
END
$$;

ALTER TABLE documents
    ADD CONSTRAINT documents_app_known CHECK (app IN ('turaword', 'turappt', 'turaexcel'));
