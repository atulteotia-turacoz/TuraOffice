-- Canva's integration credentials entered by a superadmin on the Admin page (or with
-- `turaoffice-admin canva credentials`), so no shell access is needed (docs/canva.md). The client ID
-- is kept in plain text; the client secret is sealed by the server (ChaCha20-Poly1305 with
-- TURAOFFICE_SECRET_KEY) before it reaches the database and is never shown again.
-- TURAOFFICE_CANVA_CLIENT_ID and TURAOFFICE_CANVA_CLIENT_SECRET in the server's environment, when
-- set, win over these.
ALTER TABLE canva_settings
    ADD COLUMN client_id            text        NULL,
    ADD COLUMN sealed_client_secret bytea       NULL,
    ADD COLUMN credentials_set_at   timestamptz NULL,
    ADD COLUMN credentials_set_by   bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    ADD CONSTRAINT canva_settings_credentials_both CHECK ((client_id IS NULL) = (sealed_client_secret IS NULL));
