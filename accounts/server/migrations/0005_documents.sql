-- Shared documents (docs/shared-documents.md): TuraWord documents and TuraPPT presentations kept on
-- the server, their versions, the people they are shared with and the edit lock. The bytes of each
-- version are files under TURAOFFICE_DOCUMENTS_DIR; only their size, SHA-256 and file name are here.
CREATE TABLE documents (
    id              text        PRIMARY KEY CHECK (id ~ '^[A-Za-z0-9_-]{22}$'),
    app             text        NOT NULL CHECK (app IN ('turaword', 'turappt')),
    name            text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    owner_id        bigint      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- The current version and its size.
    version         integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    size            bigint      NOT NULL CHECK (size >= 0),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    updated_by      bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    -- The edit lock: at most one per document. It counts only while lock_expires_at is ahead.
    lock_user       bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    lock_token      text        NULL,
    lock_expires_at timestamptz NULL
);

CREATE INDEX documents_owner_id ON documents (owner_id);

-- Every save adds one; kept until the document is deleted.
CREATE TABLE document_versions (
    document_id text        NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    version     integer     NOT NULL CHECK (version >= 1),
    size        bigint      NOT NULL CHECK (size >= 0),
    sha256      bytea       NOT NULL,
    -- The file in the document's folder (a restored version shares the file it copies).
    blob        text        NOT NULL CHECK (blob ~ '^[A-Za-z0-9-]{1,64}$'),
    author_id   bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (document_id, version)
);

-- The other accounts a document is shared with (the owner is not listed here).
CREATE TABLE document_shares (
    document_id text        NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    user_id     bigint      NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role        text        NOT NULL CHECK (role IN ('viewer', 'editor')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (document_id, user_id)
);

CREATE INDEX document_shares_user_id ON document_shares (user_id);
