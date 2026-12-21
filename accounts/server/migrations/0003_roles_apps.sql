-- One account server for TuraWord and TuraPPT: roles (user, admin, superadmin), the apps each
-- account may use, and when it last signed in.
ALTER TABLE users ADD COLUMN role text NOT NULL DEFAULT 'user' CHECK (role IN ('user', 'admin', 'superadmin'));
UPDATE users SET role = 'admin' WHERE is_admin;
ALTER TABLE users DROP COLUMN is_admin;

ALTER TABLE users
    ADD COLUMN apps text[] NOT NULL DEFAULT ARRAY['turaword', 'turappt']::text[]
        CHECK (apps <@ ARRAY['turaword', 'turappt']::text[]),
    ADD COLUMN last_login_at timestamptz NULL;

-- The apps the accounts made with an invite may use.
ALTER TABLE invites
    ADD COLUMN apps text[] NOT NULL DEFAULT ARRAY['turaword', 'turappt']::text[]
        CHECK (apps <@ ARRAY['turaword', 'turappt']::text[]);
