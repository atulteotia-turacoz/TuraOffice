# craft-chatgpt-signin

Our own crate (TuraOffice, MIT OR Apache-2.0). "Sign in with ChatGPT" with ChatGPT plan usage, as OpenAI
describes it for open-source and locally run apps
(<https://developers.openai.com/siwc/token-sharing-open-source> and its pages Sign in, Accounts and
sessions, Token reference, Models and inference, Errors and recovery, Preview limitations, and the UI/UX
guidelines), and the Responses API requests made with the person's own token from their own computer.

**Three identical copies** live in the TuraOffice repository, one per app, because each app is its own
Cargo workspace:

- `TuraWord/libs/craft-chatgpt-signin`
- `TuraPPT/third_party/craft-chatgpt-signin`
- `TuraExcel/third_party/craft-chatgpt-signin`

Change all three together and keep them byte-for-byte identical
(`diff -r TuraPPT/third_party/craft-chatgpt-signin TuraExcel/third_party/craft-chatgpt-signin`).

## What it does

- Opens the system browser (the app supplies the opener) at OpenAI's authorization page and listens on
  `127.0.0.1` (port 1455 when free, else any free port; path `/auth/callback`).
- PKCE with S256, fresh `state` and `nonce` per attempt; the callback's `state` (and `iss`, when given) is
  checked before anything else.
- First sign-in: `client_id=dynamic_agent_client`, `agent_name_hint` = the app's name, and this
  computer's `ext_agent_host_id` (`urn:uuid:<UUIDv4>`, made once and kept). The issued `oaiapp_…` client
  id is read from the callback and saved; later sign-ins use it with `id_token_hint` and `login_hint`.
- Code exchange (no client secret), ID token checks (RS256 signature against OpenAI's JWKS, issuer,
  audience, expiry, nonce, same account when signing in again), and the granted scope must include
  `chatgpt.tokens.use.direct`, else plan usage stays off.
- Tokens live only on this computer: `chatgpt-signin.json` in the folder the app gives, written atomically,
  `0600` in a `0700` folder on Unix; on Windows inside the person's profile folder. They are never logged
  (`Debug` leaves them out) and never sent anywhere but OpenAI.
- Refresh five minutes before expiry; the rotated refresh token is saved with the new access token;
  refreshes are serialised in the process and across processes (a lock file). A refresh token that can't be
  used clears the tokens (sign in again); network and server failures keep them.
- Sign out revokes the refresh token (retrying network failures), then clears the tokens, keeping the
  client id and host id. When revocation isn't confirmed the result says so.
- `GET /v1/models` (only `visibility == "list"`, OpenAI's order) and `POST /v1/responses` with
  `"store": false, "stream": true`, `instructions` (never a system message), the full history in `input`,
  and no unsupported options. The event stream counts as success only at `response.completed`;
  `response.failed`, `response.incomplete`, `error` and a stream that ends early are errors with their
  codes (`subscription_sharing_usage_limit_exceeded`, `…_user_not_eligible`, `…_route_not_supported`, …).
- Cancel stops reading at the next piece of the stream and closes the connection.

Desktop only: OpenAI requires partner approval for hosted web apps, and a browser can't run a loopback
listener.

`fake` feature: `fake::FakePlan`, an in-memory `Plan` for the apps' tests.

## Tests

`cargo test -p craft-chatgpt-signin` runs the unit tests and the whole flow against a local server that
plays OpenAI (`src/testserver.rs`). `testdata/test-only-rsa-2048.pk8` is a throwaway RSA key made for these
tests only, to sign test ID tokens; it is not used anywhere else and protects nothing.

The real flow against OpenAI hasn't been run from this repository (it needs a ChatGPT account).
