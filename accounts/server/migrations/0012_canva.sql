-- Canva (docs/canva.md): each person may connect their own Canva account to TuraPPT and TuraWord
-- through the server, which keeps the integration's client secret.
--
-- The organisation-wide switch (the Admin page, `turaoffice-admin canva`), off until a superadmin
-- turns it on. One row only.
CREATE TABLE canva_settings (
    id         smallint    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    enabled    boolean     NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by bigint      NULL REFERENCES users (id) ON DELETE SET NULL
);
INSERT INTO canva_settings (id) VALUES (1);

-- Each account: whether an administrator turned Canva off for it, and its consent to the Canva
-- notice (the version agreed to; the server asks again when the notice changes).
ALTER TABLE users
    ADD COLUMN canva_disabled             boolean     NOT NULL DEFAULT false,
    ADD COLUMN canva_consent_at           timestamptz NULL,
    ADD COLUMN canva_consent_version      integer     NULL,
    ADD COLUMN canva_consent_withdrawn_at timestamptz NULL;

-- Each person's Canva tokens, encrypted by the server (ChaCha20-Poly1305 with TURAOFFICE_SECRET_KEY)
-- before they reach the database. Disconnecting revokes them at Canva and deletes the row.
CREATE TABLE canva_tokens (
    user_id        bigint      PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    sealed_access  bytea       NOT NULL,
    sealed_refresh bytea       NOT NULL,
    expires_at     timestamptz NOT NULL,
    scope          text        NOT NULL,
    connected_at   timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);
