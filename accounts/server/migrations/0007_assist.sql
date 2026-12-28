-- The AI writing assistant (docs/ai-assistant.md): each person's own Claude (Anthropic) and
-- OpenAI API keys, encrypted by the server (ChaCha20-Poly1305 with TURAOFFICE_SECRET_KEY) before
-- they reach the database, with only the last four characters kept readable; the provider each
-- person prefers; and whether an administrator turned the assistant off for the account.
CREATE TABLE assist_keys (
    user_id    bigint      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider   text        NOT NULL CHECK (provider IN ('claude', 'openai')),
    sealed     bytea       NOT NULL,
    last4      text        NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, provider)
);

ALTER TABLE users
    ADD COLUMN assist_provider text NULL CHECK (assist_provider IN ('claude', 'openai')),
    ADD COLUMN assist_disabled boolean NOT NULL DEFAULT false;
