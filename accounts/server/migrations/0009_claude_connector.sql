-- The Claude connector (docs/claude-connector.md): people who use Claude in the browser (claude.ai)
-- add TuraOffice as a custom connector and Claude reads and writes their shared documents over MCP,
-- authorised with OAuth 2.1 on this server.
--
-- Two new ways of using the AI assistant an administrator can allow or forbid, both on by default:
-- the claude.ai connector, and the desktop apps' local MCP bridge to the Claude Desktop app
-- (`claude_desktop`; the apps ask GET /v1/assist before acting).
ALTER TABLE assist_settings
    ADD COLUMN claude_connector boolean NOT NULL DEFAULT true,
    ADD COLUMN claude_desktop boolean NOT NULL DEFAULT true;

-- OAuth clients: registered by Dynamic Client Registration (`dcr`, client_id made here) or described
-- by their Client ID Metadata Document (`cimd`, client_id is the document's HTTPS URL; kept as last
-- fetched). Clients are public: no secrets.
CREATE TABLE oauth_clients (
    client_id     text        PRIMARY KEY CHECK (char_length(client_id) BETWEEN 1 AND 512),
    kind          text        NOT NULL CHECK (kind IN ('dcr', 'cimd')),
    client_name   text        NOT NULL CHECK (char_length(client_name) <= 200),
    redirect_uris text[]      NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

-- Authorisation codes waiting to be exchanged, by their SHA-256; each is used once, within minutes.
CREATE TABLE oauth_codes (
    code_hash      bytea       PRIMARY KEY,
    client_id      text        NOT NULL,
    user_id        bigint      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    redirect_uri   text        NOT NULL,
    code_challenge text        NOT NULL,
    resource       text        NOT NULL,
    scope          text        NOT NULL,
    expires_at     timestamptz NOT NULL
);

-- One connection of a Claude client to an account, made when the person allowed it on the consent
-- page (with the version of the AI notice they had agreed to). Disconnecting sets revoked_at.
CREATE TABLE oauth_grants (
    id              bigserial   PRIMARY KEY,
    user_id         bigint      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    client_id       text        NOT NULL,
    client_name     text        NOT NULL,
    redirect_host   text        NOT NULL,
    resource        text        NOT NULL,
    scope           text        NOT NULL,
    consent_version integer     NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_used_at    timestamptz NULL,
    revoked_at      timestamptz NULL
);

CREATE INDEX oauth_grants_user_id ON oauth_grants (user_id);

-- Access tokens (short-lived) and refresh tokens (rotated on every use) of a grant, by their
-- SHA-256 only. A used refresh token is kept until it expires, to notice it being used again.
CREATE TABLE oauth_tokens (
    token_hash bytea       PRIMARY KEY,
    grant_id   bigint      NOT NULL REFERENCES oauth_grants (id) ON DELETE CASCADE,
    kind       text        NOT NULL CHECK (kind IN ('access', 'refresh')),
    expires_at timestamptz NOT NULL,
    used_at    timestamptz NULL
);

CREATE INDEX oauth_tokens_grant_id ON oauth_tokens (grant_id);
