-- Sharing by link (docs/shared-documents.md): what a document's link `/d/<id>` gives besides the
-- people it is shared with by name, as which role, until when; who came through the link; and the
-- organisation-wide settings for "Anyone with the link" and online resources in the apps.
--
-- Documents that exist keep working as before: their link gives nothing to people not named
-- ('people'). New documents get the app's choice (by default everyone in the organisation with the
-- link may edit).
ALTER TABLE documents
    ADD COLUMN link_scope      text        NOT NULL DEFAULT 'people' CHECK (link_scope IN ('people', 'org', 'anyone')),
    ADD COLUMN link_role       text        NOT NULL DEFAULT 'viewer' CHECK (link_role IN ('viewer', 'editor')),
    ADD COLUMN link_expires_at timestamptz NULL;

-- A row with via_link = true is someone who opened the link: listed while the link works, with
-- the link's role (its own role column is not used then).
ALTER TABLE document_shares
    ADD COLUMN via_link boolean NOT NULL DEFAULT false;

-- One row only. Set on the Admin page or with `turaoffice-admin settings`.
CREATE TABLE org_settings (
    id               smallint    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    anyone_links     boolean     NOT NULL DEFAULT false,
    online_resources boolean     NOT NULL DEFAULT true,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    updated_by       bigint      NULL REFERENCES users (id) ON DELETE SET NULL
);
INSERT INTO org_settings (id) VALUES (1);
