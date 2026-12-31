-- The organisation's template library (docs/templates.md): presentation, document and workbook
-- templates a superadmin or a template manager uploads, which people of each app start new files
-- from. The bytes of each template and its thumbnail are files under TURAOFFICE_TEMPLATES_DIR;
-- only their size, SHA-256 and file name are here.

-- The per-account permission to upload, change and delete templates (superadmins always may).
ALTER TABLE users ADD COLUMN template_manager boolean NOT NULL DEFAULT false;

CREATE TABLE templates (
    id            text        PRIMARY KEY CHECK (id ~ '^[A-Za-z0-9_-]{22}$'),
    app           text        NOT NULL CHECK (app = ANY (ARRAY['turaword', 'turappt', 'turaexcel'])),
    name          text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    -- The client or brand it is for (free text; empty: none), its category and description.
    client        text        NOT NULL DEFAULT '' CHECK (char_length(client) <= 100),
    category      text        NOT NULL DEFAULT '' CHECK (char_length(category) <= 60),
    description   text        NOT NULL DEFAULT '' CHECK (char_length(description) <= 1000),
    -- The name the file downloads as (its extension says template or document).
    file_name     text        NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 220),
    -- The file: replaced as a whole, each replacement one version more.
    version       integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    size          bigint      NOT NULL CHECK (size >= 0),
    sha256        bytea       NOT NULL,
    blob          text        NOT NULL CHECK (blob ~ '^[A-Za-z0-9-]{1,64}$'),
    -- The PNG thumbnail, when there is one.
    thumb_blob    text        NULL CHECK (thumb_blob ~ '^[A-Za-z0-9-]{1,64}$'),
    thumb_size    bigint      NULL CHECK (thumb_size >= 0),
    thumb_sha256  bytea       NULL,
    -- 'org': everyone who may use the app; 'people': only the accounts in template_people.
    visibility    text        NOT NULL DEFAULT 'org' CHECK (visibility IN ('org', 'people')),
    created_by    bigint      NULL REFERENCES users (id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    updated_by    bigint      NULL REFERENCES users (id) ON DELETE SET NULL
);

CREATE INDEX templates_app ON templates (app);

-- The accounts a 'people' template is for.
CREATE TABLE template_people (
    template_id text   NOT NULL REFERENCES templates (id) ON DELETE CASCADE,
    user_id     bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (template_id, user_id)
);

CREATE INDEX template_people_user_id ON template_people (user_id);

-- One row only. Set on the Templates admin page or with `turaoffice-admin template settings`.
CREATE TABLE template_settings (
    id           smallint    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    -- Macro-enabled templates (.potm, .dotm, .xltm, ...) and files with a VBA project are refused
    -- unless a superadmin allows them.
    allow_macros boolean     NOT NULL DEFAULT false,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    updated_by   bigint      NULL REFERENCES users (id) ON DELETE SET NULL
);
INSERT INTO template_settings (id) VALUES (1);
