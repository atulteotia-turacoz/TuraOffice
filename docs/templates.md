# The organisation's template library

The TuraOffice server keeps a library of templates people start new files from: presentation
templates for TuraPPT (`.potx`, or a `.pptx` to start from), document templates for TuraWord
(`.dotx`, `.docx`) and workbook templates for TuraExcel (`.xltx`, `.xlsx`). Client and brand
templates belong here, uploaded by an administrator: they are never shipped inside the apps or
kept in this repository.

## Who does what

- **Superadmins** and accounts with the **template manager** permission upload templates, change
  their details, replace their files and thumbnails, and delete them. A superadmin gives the
  permission on the Admin page (the "Make template manager" button in the Accounts table), with
  `POST /v1/admin/users/{id}/template-manager` or with
  `sudo turaoffice-admin template manager grant --email someone@example.com`.
- **Everyone else** who may use an app lists and downloads its templates: those made available to
  everyone, and those made available to them by name.
- Macro-enabled templates (`.potm`, `.dotm`, `.xltm`, `.pptm`, `.docm`, `.xlsm`) and files with a
  VBA project or ActiveX controls are refused unless a superadmin allows them (the Templates page,
  `PUT /v1/admin/template-settings` or `turaoffice-admin template settings --allow-macros yes`).

## Each template

A file (checked by its content: a zip whose `[Content_Types].xml` names a template or document of
the app; the extension must agree), the app, a name, the client or brand it is for (free text), a
category, a description, an optional PNG thumbnail (the apps render one when they publish), a
version that grows each time the file is replaced, who uploaded it and when it changed, and who
may use it: everyone who may use the app, or only the people named. Files are at most
`TURAOFFICE_MAX_TEMPLATE_MB` (100 MB by default); thumbnails 2 MB.

## The website

`/admin/templates` (linked from the Admin page, and from the account page of template managers):
add a template with its details, filter the library by app, client and words, see each
template's thumbnail, edit its details, replace its file or thumbnail, download or delete it.
Superadmins also set whether macro-enabled templates are allowed.

## The API

`GET /v1/templates?app=&client=&q=` lists what the caller may see, with the clients among them and
whether the caller may manage the library; `GET /v1/templates/{id}`, `/file` (with an `ETag` of the
file's SHA-256 and `304` for `If-None-Match`) and `/thumbnail`. Managers: `POST /v1/templates?app=&name=&…`
with the file as the body, `PATCH /v1/templates/{id}`, `PUT /v1/templates/{id}/file`,
`PUT|DELETE /v1/templates/{id}/thumbnail`, `DELETE /v1/templates/{id}`. The same authentication as
shared documents: a bearer token from the apps, the website's cookie and `X-CSRF-Token` from the
browser versions. A template the caller may not see is 404. [account-server.md](account-server.md)
lists every field and error code.

## The command line

```sh
sudo turaoffice-admin template list [--app turappt]
sudo turaoffice-admin template add --app turappt --file Brand.potx --name "Brand deck" \
  --client "Brand" --category Presentation [--people a@example.com,b@example.com] [--thumbnail t.png]
sudo turaoffice-admin template replace ID --file Brand.potx
sudo turaoffice-admin template delete ID
sudo turaoffice-admin template manager grant|revoke --email someone@example.com
sudo turaoffice-admin template managers
sudo turaoffice-admin template settings [--allow-macros yes|no]
```

## Storage

Template files live in `TURAOFFICE_TEMPLATES_DIR`, by default the `templates` folder inside
`TURAOFFICE_DOCUMENTS_DIR` (`/var/lib/turaoffice/documents/templates`): the service may already write
there and the nightly backup already archives it. Their details are in the database (migration 11:
`templates`, `template_people`, `template_settings` and `users.template_manager`).
