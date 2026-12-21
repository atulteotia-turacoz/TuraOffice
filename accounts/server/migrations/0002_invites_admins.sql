-- Administrators, disabled accounts and sign-up by invite code.
ALTER TABLE users
    ADD COLUMN is_admin    boolean     NOT NULL DEFAULT false,
    ADD COLUMN disabled_at timestamptz NULL;

-- An invite code lets `max_uses` people create an account. Only the SHA-256 of the code is kept:
-- the code itself is shown once, when it is made.
CREATE TABLE invites (
    id         bigserial   PRIMARY KEY,
    code_hash  bytea       NOT NULL UNIQUE,
    label      text        NOT NULL DEFAULT '',
    -- NULL: made with the server's command line.
    created_by bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NULL,
    max_uses   integer     NOT NULL DEFAULT 1 CHECK (max_uses > 0),
    uses       integer     NOT NULL DEFAULT 0 CHECK (uses >= 0 AND uses <= max_uses),
    revoked_at timestamptz NULL
);

-- The invite each account was created with (NULL: before invites, open sign-up, or the command line).
ALTER TABLE users ADD COLUMN invite_id bigint NULL REFERENCES invites (id) ON DELETE SET NULL;
