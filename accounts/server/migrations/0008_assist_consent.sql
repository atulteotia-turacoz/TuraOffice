-- The AI assistant, version 2 (docs/ai-assistant.md).
--
-- Each person's explicit consent to send document text to an AI provider: when they agreed and to
-- which version of the notice (the server asks again when the notice changes), and when they last
-- withdrew it. Withdrawing clears the consent.
ALTER TABLE users
    ADD COLUMN assist_consent_at           timestamptz NULL,
    ADD COLUMN assist_consent_version      integer     NULL,
    ADD COLUMN assist_consent_withdrawn_at timestamptz NULL;

-- The organisation-wide switch, set on the Admin page or with `turaoffice-admin assist`: whether the
-- assistant is on for everyone, and which ways of using it are allowed: signing in with one's own
-- ChatGPT account in the desktop apps (on by default) and one's own API keys saved on the website
-- (off by default). One row only.
CREATE TABLE assist_settings (
    id             smallint    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    enabled        boolean     NOT NULL DEFAULT true,
    chatgpt_signin boolean     NOT NULL DEFAULT true,
    api_key        boolean     NOT NULL DEFAULT false,
    updated_at     timestamptz NOT NULL DEFAULT now(),
    updated_by     bigint      NULL REFERENCES users (id) ON DELETE SET NULL
);
INSERT INTO assist_settings (id) VALUES (1);
