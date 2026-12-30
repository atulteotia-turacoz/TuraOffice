-- Builds the made-up reference library fixtures with the sqlite3 shell (see ATTRIBUTION.md):
--   sqlite3 :memory: < make-libraries.sql   (run in this folder)
-- A table shaped like an EndNote library's `refs` table, small pages so the table needs interior
-- pages, one abstract long enough for overflow pages, one reference in the trash; then the same
-- database in write-ahead-log mode with one more reference still only in the log.
.open library.eni
PRAGMA page_size = 512;
CREATE TABLE refs (id INTEGER PRIMARY KEY AUTOINCREMENT, trash_state INTEGER NOT NULL DEFAULT 0, text_styles TEXT NOT NULL DEFAULT "", reference_type INTEGER NOT NULL DEFAULT 0, author TEXT NOT NULL DEFAULT "", year TEXT NOT NULL DEFAULT "", title TEXT NOT NULL DEFAULT "", pages TEXT NOT NULL DEFAULT "", secondary_title TEXT NOT NULL DEFAULT "", volume TEXT NOT NULL DEFAULT "", number TEXT NOT NULL DEFAULT "", secondary_author TEXT NOT NULL DEFAULT "", place_published TEXT NOT NULL DEFAULT "", publisher TEXT NOT NULL DEFAULT "", edition TEXT NOT NULL DEFAULT "", keywords TEXT NOT NULL DEFAULT "", date TEXT NOT NULL DEFAULT "", abstract TEXT NOT NULL DEFAULT "", label TEXT NOT NULL DEFAULT "", url TEXT NOT NULL DEFAULT "", isbn TEXT NOT NULL DEFAULT "", accession_number TEXT NOT NULL DEFAULT "", alternate_title TEXT NOT NULL DEFAULT "", electronic_resource_number TEXT NOT NULL DEFAULT "", language TEXT NOT NULL DEFAULT "");
INSERT INTO refs (reference_type, author, year, title, pages, secondary_title, alternate_title, volume, number, keywords, electronic_resource_number, url)
  VALUES (0, 'Rivera, Alex B.' || char(13) || 'Mei, Chris', '2019', 'Sleep and memory in older adults', '112-119', 'Journal of Sleep Research', 'J Sleep Res', '28', '3', 'sleep' || char(13) || 'memory', '10.1000/jsr.1', 'https://example.org/a' || char(13) || 'https://example.org/b');
INSERT INTO refs (reference_type, author, year, title, publisher, place_published) VALUES (1, 'Lee, Dana', '2021', 'Clinical Trials', 'Example Press', 'Boston');
INSERT INTO refs (trash_state, author, year, title) VALUES (1, 'Gone, Ann', '2000', 'A reference in the trash');
INSERT INTO refs (reference_type, author, year, title, secondary_title, abstract) VALUES (0, 'Okafor, Ngozi', '2020', 'A long abstract', 'Example Journal', 'Begin.' || replace(hex(zeroblob(2500)), '00', 'ab ') || 'End.');
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40)
  INSERT INTO refs (reference_type, author, year, title, secondary_title) SELECT 0, 'Author' || i || ', Example', '2010', 'Filler reference number ' || i || ' with a title long enough to fill the small pages of this test library quickly', 'Filler Journal' FROM n;
.open wal.eni
PRAGMA page_size = 512;
PRAGMA journal_mode = WAL;
PRAGMA wal_autocheckpoint = 0;
CREATE TABLE refs (id INTEGER PRIMARY KEY AUTOINCREMENT, trash_state INTEGER NOT NULL DEFAULT 0, reference_type INTEGER NOT NULL DEFAULT 0, author TEXT NOT NULL DEFAULT "", year TEXT NOT NULL DEFAULT "", title TEXT NOT NULL DEFAULT "");
PRAGMA wal_checkpoint(TRUNCATE);
INSERT INTO refs (author, year, title) VALUES ('Park, Jae', '2018', 'In the main file');
PRAGMA wal_checkpoint(TRUNCATE);
INSERT INTO refs (author, year, title) VALUES ('Kim, Sun', '2022', 'Only in the log');
.shell cp wal.eni wal-copy.eni && cp wal.eni-wal wal-copy.eni-wal
.open :memory:
.shell rm -f wal.eni wal.eni-wal wal.eni-shm && mv wal-copy.eni wal.eni && mv wal-copy.eni-wal wal.eni-wal
