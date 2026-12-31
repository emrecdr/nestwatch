# Nestwatch — Security Model

Nestwatch lets a parent, from another device on the **same home network**, log into a web
page and control a child's Windows PC (screenshot, list/kill apps, lock or shut down, set a
curfew, set screen-time/app-limit rules, change the password). Because those are powerful,
partly destructive actions, the security goal is narrow and concrete:

> **Only the parent, from a device on the home LAN, can reach the controls — and every access
> is recorded so it's visible.**

This document is the threat model and the list of protections. It is scoped to a home LAN and
a single parent; it deliberately does **not** try to be safe against a determined attacker who
already has administrator rights on the PC, or against the wider internet. Against an administrator
who is *not* determined — a child who is a local administrator, say — it raises the bar; the
[README's *Tamper-resistance — and its limits*](../README.md#tamper-resistance--and-its-limits) lists what one who looks up how can still do.

---

## What an authenticated session can do (the "prize")

One valid login unlocks all of it, so the whole model reduces to *who can get an
authenticated session*:

| Capability | Endpoint |
|---|---|
| See the live screen | `GET /api/screenshot?tier=preview\|full` |
| List running apps | `GET /api/processes` |
| Kill any app | `POST /api/processes/{pid}/kill` |
| Lock the screen | `POST /api/lock` |
| Power off the PC | `POST /api/shutdown` |
| **Download the whole recorded history** | `GET /api/export` |
| Read / change the curfew | `GET`·`POST /api/curfew` |
| **Push tonight's bedtime back** (+15/+30/+60, stacking, until the trusted clock passes it) | `POST /api/curfew/extend` |
| Read / change usage rules (budget, blocklist, per-app limits) | `GET`·`POST /api/rules` |
| Read the access log / usage history | `GET /api/audit`, `GET /api/usage` |
| Read the screen-time report for any day, week or month still held — per-day totals, minutes per hour and per app, today so far included | `GET /api/screentime` |
| See pending time requests | `GET /api/time-requests` |
| Approve / deny a time request (grants screen time) | `POST /api/time-requests/{id}/approve`·`deny` |
| Grant screen time directly, without a request | `POST /api/extra-time` |
| Give one app limit or app group extra minutes **for today only** (the saved limit is untouched) | `POST /api/app-extra`, `POST /api/app-extra/undo` |
| **Issue single-use offline codes** that grant screen time with no network and no login | `GET`·`POST /api/time-codes` |
| **Install, configure and remove integrations** that let a named outside caller grant screen time — including how many minutes each one earns, which `POST /api/extra-time` never reads from the push | `GET /api/providers`, `POST /api/providers/{name}`·`{name}/delete` |
| Save, apply and delete routines — one click replaces the whole rule set, and a routine given a **schedule** applies itself while its window is open | `GET`·`POST /api/routines`, `POST /api/routines/{name}/apply`·`delete` |
| **Re-anchor the trusted clock** | `POST /api/re-anchor` |
| Set the language of everything the child is shown | `GET`·`POST /api/language` |
| Change the control password | `POST /api/password` |

`POST /api/password` keeps the parent logged in (rotating their session id) and **does** revoke
every other session (see §4).

**One device can now be signed out on its own.** `GET /api/sessions` lists every signed-in device —
what it is, when it first appeared, and what its pairing is worth — and
`POST /api/sessions/{handle}/revoke` ends exactly one. Until this existed, rotating the password was
the only revocation there was, so a phone left in a taxi cost every other device a re-pair; a remedy
that expensive is one people postpone, which is the worst property a revocation lever can have.

Two properties of that list are load-bearing:

- **It hands out a handle, never a session id.** The handle is a salted SHA-256 of the id, with a
  per-process salt, so it identifies a row and authenticates nothing. Putting the id in the response
  would have written a live credential into the parent's dashboard — in the one feature whose whole
  purpose is containing a leaked cookie. This is what OWASP's session guidance recommends for
  exactly this case.
- **A device is described by what it announced, not by where the packet came from.** Source IP is
  not an identity here: a router that masquerades a VPN tunnel collapses every remote device into
  one address, which is precisely the deployment this feature exists to serve. The user agent it
  reports is truncated on the way in and rendered through a text binding, never a markup sink,
  because it is attacker-influenced text on its way to the parent's screen.

**Every row above needs a session whose scope is `Dashboard`.** A pairing token records what it is
worth when it is *minted*, and redeeming it carries that across: `nestwatch pair` mints a dashboard
token, which is what a person scanning it needs and what the Android app needs;
`nestwatch pair --integration <name>` mints one that may reach `POST /api/extra-time`,
`GET /api/usage/today` and `POST /api/providers/<name>/secret` — its own name only, to forward the
session a probe runs with — and nothing else, and whose grants are attributed to `<name>` whatever
the request body says.

**And only while `<name>` is installed and enabled** — the registry entry is the authority, not
merely the policy. Switching an integration off refuses both of its routes, and removing it revokes
every session that pairing minted. Before `O92` neither did: the entry and the credential were two
objects sharing a name, so a removed integration went on reading the child's day until the absolute
session cap expired. The read is the half that was missed, because `extra_time` had always asked
the registry before granting and nothing asked it before answering.

**And the read answers one field, not seventeen.** Reaching a route and learning everything it
says are separate grants, and only the first was ever decided: `GET /api/usage/today` was put on
that allowlist so an integration could read back the grant it had just pushed, and the route it was
handed answers the dashboard's whole day — per-app minutes, group pools, focused windows, and up to
`MAX_PAGES` window titles. An integration-scoped caller now receives
`auth::INTEGRATION_USAGE_FIELDS`, which is `extra_mins`. `Scope::Dashboard` is unchanged, because
the same route is the browser's and the Android client's.

**Plus its own gate, where it has one.** A gated provider's grant raises its gate and never reaches
`extra_mins`, so that field alone told a parent a real grant had failed. An integration whose
provider has a gate also reads `gate` — `{lifted, earned_mins}`, whether the work *it* reported met
the bar today and how far *its* rungs raised the gate (`Config::gate_read_back`). Both are facts the
integration caused; nothing else of the child's day is added.

**A pairing may now be minted from the dashboard, behind a second password check.**
`POST /api/providers/{name}/pair` mints an `Integration`-scoped token for an installed provider.
Until this, `pairing::mint` had one caller — `nestwatch pair`, behind `install::ensure_elevated`.

That elevation check was never a policy about credentials, which is what made this decidable: its
own comment records that minting writes into the ACL-locked data dir, so the *CLI* needs elevation
the way `install` does. The service already runs as SYSTEM and can write that file.

What *is* a real trade is the exposure model. `pairing`'s module doc states the one the console
gave: the token is printed on a screen in the child's house, so the window is "while the parent is
standing at the machine, and it closes the instant they scan". Minting from the dashboard replaces
that with an authentication model, and it cannot be narrowed back with a LAN check —
`require_lan_peer` is on the outer router, and remote access here works by terminating a tunnel
*inside* the LAN, so a remote parent and a local one are indistinguishable by design.

So the bound is **step-up authentication**: the password is re-entered for this action alone,
mirroring `change_password`'s check including the audited refusal. The minted credential is weaker
per request than the session that asked for it — a dashboard session already reaches
`POST /api/extra-time` at up to `MAX_REQUEST_MINUTES`, repeatably — but it is *durable* in a way
that session is not, and durability is what the second password buys against.

Two properties are asserted rather than described. The token is returned in a response body and
never in a URL, and the QR is inlined rather than served from a second route — a route that
rendered it would need the token as a parameter, putting a live credential in a request line and a
browser history. And the audit event records that a credential was made, never which one: the log
is readable by every dashboard session and leaves the machine through `/api/export`, so a token in
it would outlive its fifteen-minute window in the one place nothing expires.

**`GET /session` reports the registry entry as well as the credential.** Authority and installation
are two facts and reporting only one of them let a pairing screen say "working" about a link whose
every grant was refused. It is not a widening: the endpoint already answered `authenticated` and
`scope` to anyone holding the cookie, and a caller can only ask about the cookie it already
presents. What it adds is `enabled` and `minutes` for the provider that caller is *already* bound
to by name.

**This was not always true, and the gap is worth stating because the shape recurs.** Through
`0.6.0`, `auth::pair` performed the same two steps as `auth::login` and `require_auth` read one
boolean, so a paired device held this entire table. The earned-time integration's phone app stores
what pairing minted and replays it — which meant a third-party application on the child's own
device could rewrite the registry row governing it, grant as `source=parent` with no day latch and
no daily ceiling, or re-anchor the trusted clock. Measured at the time: five requests, 1200 minutes,
against a configured 30.

**A session predating scopes is refused rather than promoted.** Upgrading therefore costs a
password re-login in the browser and a fresh QR per paired device. That is deliberate: honouring an
unscoped session would have left the hole open in precisely the installs that had it.

**The scope is not a filter over the same authority — it changes who the caller *is*.** An
integration's grant is recorded against the name in its credential, so the audit line cannot be
made to say `parent` by a request that asks nicely, and `source=parent`'s un-latched path is not
reachable from an integration at all.

## Who might try to reach it (adversaries in scope)

- **A stranger on the Wi-Fi** — a guest, a visiting friend of the child, a neighbour who
  learned the Wi-Fi password, or a compromised phone/IoT device on the LAN. This is the
  primary adversary.
- **The child, who may be a standard user or a local administrator.** Handled mainly by the
  *tamper resistance* model (the SYSTEM service and its lock, the password gate on `install`,
  `uninstall` and `unlock`, and the ACLs) documented in the README; not repeated here.
  Partly handled: a child holding a paired device. A device paired with
  `--integration` can only add earned time as its own name, so a child who controls it — or who
  can reach its keychain — gains nothing beyond what the parent already granted that integration.
  A device paired for the **dashboard** is still the parent, in full; that is what a dashboard
  pairing means, and the answer to a lost one is a password change, which revokes every session.
- **Whoever could substitute the binary before it is installed** — a tampered release asset, a
  swapped download. Every other control in this document assumes the program being run is this
  program, so that assumption is worth an explicit check rather than an implicit one. See
  *Supply chain*.

Out of scope: a *determined* attacker with local Administrator on the PC (no software-only
measure is reliable against that), and exposure to the public internet (the tool is LAN-only by
design). The lock and the password gate raise the bar against an administrator who is not
determined; the [README's *Tamper-resistance — and its limits*](../README.md#tamper-resistance--and-its-limits) says how far.

---

## Trust boundaries & layered protections

Access to the controls passes through several independent layers, so a failure in one does not
open the door on its own.

### 1. Network scope — two independent gates
- **Windows Firewall rule** (`install`): inbound TCP allowed only from `LocalSubnet` on
  Private/Domain profiles. This blocks off-subnet traffic before the app even sees it. The
  installer reads the rule back after adding it and **warns loudly** if it didn't apply (this
  is non-fatal because the next gate, below, is the real guarantee).
- **App-layer LAN allowlist** (`src/security.rs::require_lan_peer`): the server itself rejects
  any client whose source IP is not private/loopback, returning `403` before any
  authentication work. This is deliberate defense-in-depth: even if the firewall rule is
  missing, disabled, or the network profile flips to *Public*, the controls are not reachable
  from off-LAN. The peer address comes from the TCP socket (`ConnectInfo`), never from a
  spoofable `X-Forwarded-For` header (there is no reverse proxy).
- **Connections that stall are closed** (`src/server.rs::install_connection_timeouts`). Both gates
  above act **per request**, so neither sees a client that opens a connection and then never sends
  one. `hyper` documents a 30-second `header_read_timeout` for exactly that, and it was **inert**
  here: applying it needs a `Timer`, `axum-server` never installs one, and the default then
  resolves to `None` silently. The timer is now installed. Verified by probe against the real
  binary in both directions, not by reading.
  <br>**The zero-byte case is now closed too, by serving one protocol instead of sniffing for
  two.** A connection that completed the TLS handshake and then sent nothing used to be held
  indefinitely: `hyper-util`'s `auto` builder parks in `ReadVersion` waiting for the 24-byte h2
  preface, and until it knows which protocol it is speaking it has built neither one's timeout
  machinery. `server.rs` now serves **HTTP/1.1 only**, which skips that state entirely and arms the
  h1 header timeout on the first poll.
  <br>**Both halves of that are required, and the second is the trap.** `axum-server` hard-codes
  `alpn_protocols = ["h2", "http/1.1"]` inside `config_from_der` — which is where
  `RustlsConfig::from_pem_file` ends up — and its `http1_only()` does not touch it. Restricting the
  server without narrowing ALPN would advertise h2, let every current browser negotiate it, and
  then feed an h2 preface to an HTTP/1.1 parser: a blank dashboard for everyone, shipped as a
  one-line cleanup. `server.rs::alpn_http1_only` narrows ALPN, and
  `serving_one_protocol_and_advertising_it_cannot_drift_apart` fails if either call is removed
  without the other.
  <br>Measured over a socket against the real binary: a client offering `h2,http/1.1` negotiates
  `http/1.1` and gets `200 OK`; a connection that sends **zero bytes is closed after 30.0 s**,
  where it was open at 66 s; a partial header block is closed after 30.0 s; and an `h2`-only client
  is refused at the handshake with TLS alert 120 (`no_application_protocol`) rather than hung.
  <br>**What HTTP/2 cost, and why it was affordable here.** `/api/events` is one long-lived
  connection per tab, and HTTP/1.1 browsers cap at six per origin — so a parent with many tabs open
  can run out. That degrades rather than breaks: the stream is explicitly optional
  (`assets/app.js` returns early when `EventSource` is unavailable) and everything behind it is
  refetched by the 60-second poll, which is the arrangement the client was written for.
  <br>**Still open:** nothing bounds the *number* of connections. `axum-server`'s accept loop
  spawns a task per connection with no semaphore, so the leak is now self-healing (30 s after the
  attack stops) rather than permanent, but its peak is unchanged. See `O81`.

### 2. Transport — TLS with a verifiable identity
- All traffic is HTTPS (rustls, TLS 1.2+). The password and screenshots never travel in clear.
- The certificate is **self-signed**, so the browser shows a one-time trust warning. To tell
  the real server from a LAN impostor, `install` prints the certificate's **SHA-256
  fingerprint** — verify it once against what the browser shows (trust-on-first-use). Certs
  are valid for **825 days** (the maximum Apple accepts) and carry the `serverAuth` usage, so
  they work on iPhones/Macs as well as desktops.
- **Known residual risk:** a parent trained to click through the warning could be
  man-in-the-middled by an attacker on the LAN presenting their own self-signed cert. The
  fingerprint check is the mitigation; a fully warning-free fix (a trusted certificate) is
  tracked as future work and is out of the LAN-only scope.

### 3. Authentication
- A single password, stored only as an **Argon2id** hash (memory-hard), verified off the async
  runtime. **Minimum 8 characters**, with no composition rules and a small blocklist of the
  passwords an attacker reaches first (`12345678`, `password123`, a repeated character, a short
  block repeated). NIST SP 800-63B Rev 4 (final, July 2025) prohibits requiring mixed character
  classes and requires a blocklist instead, so digits-only is accepted: eight digits is 10^8
  against a memory-hard hash behind the throttling below, which is not the weak link — `12345678`
  is, and that is what the blocklist stops.
- **On the length**: Rev 4 asks for 15 characters where a password is the *only* factor, which
  this is. Eight is a deliberate departure, because the exposure differs from the internet-facing
  systems that guidance is written for: an attacker must already be on the home network before
  the prompt is reachable at all, and then meets serialized Argon2id plus per-IP throttling. The
  practical failure here is a password too long to recall ending up on a sticky note beside the
  machine the child uses, which is a worse outcome than a short one the parent remembers.
  Recorded rather than quietly chosen, so the trade is visible.
- The verification is **serialized** (one at a time process-wide), which caps online guessing at
  one Argon2id verify at a time whatever else happens. **Measured 2026-10-05: 25.6 ms per verify
  on an Apple M4 Pro**, so about 39 guesses a second — 3.4 million a day — on fast hardware, and
  fewer on a family PC. That is a ceiling, not a margin: it is what a guesser gets once the
  throttle below is out of the way.
- **Per-device rate limiting** (`src/auth.rs::LoginLimiter`, keyed by
  `src/security.rs::throttle_key`): after five wrong passwords only the *offending* device is locked
  out, for a minute. A device is its source address, with one exception that carries the weight:
  **every loopback address is one device, the PC itself.** Until 2026-10-05 each of the sixteen
  million addresses in 127.0.0.0/8 was its own key, and as far as anything here shows a program on
  the PC can connect from any of them — the one premise not yet confirmed on Windows, which §H11 of
  the checklist does. Reproduced against `260f4d8` on the server side: five wrong passwords locked
  127.0.0.1 and 127.0.0.2 was answered at once. The person at that PC is the child, so the
  eight-digit arithmetic above held for everyone except the one attacker it was written against:
  about 38 years to exhaust 10^8 at five a minute, about 30 days at the ceiling. A global lockout
  was deliberately avoided — it would let any device on the LAN lock the parent out (a
  denial-of-service), which OWASP warns against. So was a *delay* spanning addresses, which looks
  like the gentle version: logins wait their turn on one lock, first come first served, so a delay
  applied there grows with every request a guesser keeps queued and becomes the parent's lockout by
  another name (`O95`). Every wrong password is also counted on the dashboard's *Refused today*
  card, not only written to the audit's attempts log.
- There is a *second, separate* throttle for the unauthenticated child endpoint
  (`src/timereq.rs::SubmitLimiter`, five a minute per device, the same key) that counts **every**
  submission, not just failures — see "The child's request-more-time surface" below.

### 4. Session
- On success the session id is rotated (anti-fixation) and stored in a cookie that is
  `Secure`, `HttpOnly`, and `SameSite=Strict`.
- Sessions **persist across restarts** (`sessions.json` in the ACL-hardened data dir) and slide
  on a 30-day inactivity window (`auth::SESSION_IDLE_DAYS`), so a reboot of an auto-restarting
  service is not a penalty. Two consequences worth stating plainly:
  - That file is a set of **long-lived bearer tokens**. It inherits the SYSTEM+Administrators-only
    ACL, so the child can't read it — but anything that copies the data directory (a backup, a
    disk image) copies live credentials. Treat it like the TLS key.
  - A reboot is **no longer** an implicit "log everyone out" lever, which it used to be.
- The sliding window is bounded by an **absolute cap** (`auth::SESSION_MAX_DAYS`, also 30 days,
  enforced in `require_auth` against the `first_seen` recorded at sign-in). Without it a device
  opened daily slid forever, which is the failure OWASP's session-management guidance names and
  which NIST SP 800-63B bounds at 30 days for a password-only (AAL1) session. A session that
  hits the cap is flushed on its next request, whatever the idle clock says.
- Changing the password (`POST /api/password`) re-hashes with Argon2id, persists, **signs every
  other device out**, and rotates the caller's own id so the parent stays logged in.
- A **single** leaked cookie is revoked without disturbing anything else:
  `POST /api/sessions/{handle}/revoke` (`sessionstore::revoke`), listed by
  `GET /api/sessions`. The handle is a salted SHA-256 prefix, never the session id, so the
  list a parent reads cannot be replayed as the credential it describes. Password change
  remains the blunt instrument for "sign out everything"; it is no longer the only one.
- **CSRF:** three layers. `SameSite=Strict` on the cookie; every state-changing endpoint that takes
  a JSON body also requires `Content-Type: application/json`, forcing a CORS preflight that fails
  closed; and an **origin check** on every request (`src/security.rs::require_same_origin`).
  - The origin check exists because the first two leave a real hole. A "site" is scheme +
    registrable domain and **excludes the port**, so a page served over HTTPS from another port on
    this same machine is *same-site* and the browser attaches the parent's session cookie to it.
    **11 `/api` endpoints take no JSON body** — `/lock`, `/re-anchor`, `/shutdown`, `.../kill`,
    `.../approve`, `.../deny`, `.../apply`, `/routines/{name}/delete`, `/providers/{name}/delete`,
    `/sessions/{handle}/revoke` and `/curfew/extend/undo` — so nothing forces a preflight for
    them and a plain HTML form reaches them. (`.../approve` accepts a body, for the amount, and
    works without one, so it belongs here. Counted from the router and the handler
    signatures, not by hand: it read *seven* from 2026-08-19 until 2026-09-04 and drifted three
    times in between, once per route added, each time with the whole suite green.
    `tests/doc_claims.rs` now fails when it drifts again.) The child has an account on this PC
    and can serve such a page from it. This
    was **demonstrated**, not theorised: with the middleware removed, a same-site `POST` carrying
    the parent's cookie killed a process and returned `200` (`tests/origin.rs`).
  - `Sec-Fetch-Site` distinguishes `same-origin` from `same-site`, which is exactly what the cookie
    attribute cannot. Browsers forbid page scripts from setting any `Sec-` header, so it can't be
    forged. We allow `same-origin`, `none` (a typed URL, a bookmark, the pairing QR), and a
    top-level navigation `GET` (following a link still works) — and reject the rest. A cross-site
    **form POST** is also a navigation, so the `GET`-only condition is load-bearing; there's a test
    pinning it.
  - **When `Sec-Fetch-Site` is absent, the request is judged on `Origin` instead.** The header is
    younger than the devices in a lot of houses: Chrome 76 (2019) and Firefox 90 (2021), but
    **Safari only at 16.4, in March 2023**. An iPad Air 2, iPad 5 or mini 4 cannot reach that
    version and never will, and that is exactly the device a household promotes to "the thing we
    check the dashboard on". It sends the session cookie and no `Sec-` headers, so for it the
    port-confusion hole above was **wide open** until this fallback landed.
  - This corrects what this page used to say. It described the header-less case as non-browser
    clients "and pre-2020 browsers", allowed through because "they carry no ambient cookie
    authority for a third party to abuse". Two errors: the date was wrong by three years, and an
    old *browser* has a full cookie jar — that is what makes it dangerous. The sentence was true of
    `curl` and had been extended to the one case where it is backwards. OWASP's CSRF guidance calls
    an origin-verification fallback a *mandatory requirement* for any fetch-metadata implementation,
    for this reason.
  - `Origin` rather than a CSRF token or a custom header, and the choice was **forced**: WebKit has
    sent `Origin` on POST since 2008, so it covers the whole population fetch metadata misses,
    while the custom-header defence OWASP also lists would break the shipped Android client, which
    sets only `Accept` and a cookie.
  - What is compared is `Origin` against the authority the request actually arrived on — taken from
    the request URI first and the `Host` header second, **because HTTP/2 sends no `Host` header at
    all**. Reading only `Host` would have produced a guard that passes every test over HTTP/1.1 and
    admits the attack over the transport browsers actually negotiate; `tests/origin.rs` runs both
    shapes for that reason.
    <br>This server now serves **HTTP/1.1 only** (see §1), so the `:authority` branch is currently
    unreachable in production. It stays, and so do both shapes in `tests/origin.rs`: the h1-only
    decision was taken to close a connection leak, not because this guard stopped needing to handle
    h2, and re-enabling HTTP/2 must not silently re-open a hole that was already found once.
  - Still allowed through: a caller sending **neither** header — `curl`, a health probe, the
    Android client. OWASP recommends blocking there and this declines it, on a property of this
    product rather than of the web: the header-less caller here is a shipped phone app, and every
    browser engine has sent `Origin` on unsafe methods for over fifteen years, so failing closed
    would cost a real client to shut a window no current browser stands in.

### 5. Browser hardening
- Every response carries a strict **Content-Security-Policy** (`default-src 'none'`, allowing
  only the same-origin script/style the page needs, plus `blob:`/`data:` images for
  screenshots and UI icons), `frame-ancestors 'none'` / `X-Frame-Options: DENY`
  (anti-clickjacking), `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and a
  deny-all `Permissions-Policy`, plus `Cross-Origin-Opener-Policy` and
  `Cross-Origin-Resource-Policy`, both `same-origin`. HSTS is intentionally **not** set — with a
  self-signed cert a browser ignores it, and if it ever stuck it would make cert rotation an
  unrecoverable lockout.
- The two cross-origin isolation headers are here for one specific reason rather than for
  completeness: **they keep working when `Sec-Fetch-Site` is missing**, which is the same
  population the `Origin` fallback above exists for. They are enforced by the browser rather than
  asked of it, so they hold even on a request the middleware decided to admit.
  `Cross-Origin-Embedder-Policy` is deliberately absent — it gates `SharedArrayBuffer` isolation
  this page has no use for, and would constrain what it may load later for no present benefit.
- **`script-src` does not admit `'unsafe-inline'`.** Both served pages keep their JavaScript in
  `assets/app.js` and `assets/ask.js` rather than in the markup, so `'self'` covers them and a
  `<script>` appearing in the HTML cannot run. That is the directive worth having here, because
  the markup is where injected content would land. A source scan
  (`web::tests::no_inline_script_on_any_served_page`) fails the build if an inline script returns,
  since the browser refuses it silently.
- **`script-src` does not admit `'unsafe-eval'` either — it is `'self'` alone.** It used to, because
  Alpine's standard build compiles every attribute expression with `new Function`. The dashboard now
  ships Alpine's **CSP build**, which parses those expressions with its own parser and cannot reach
  a global at all, so nothing on either page can turn a string into running code. `x-data="app()"`
  became `Alpine.data("app", app)` for the same reason — a global is exactly what that build cannot
  see.
  The migration was 26 directives of 351: eleven template literals, one spread, and fourteen uses of
  `?.`/`??`, each moved into a getter or method. Those four constructs are the *only* ones the CSP
  parser rejects; property paths, ternaries, comparisons, method calls with arguments, assignment,
  `x-model` and array literals all still work in an attribute.
  Two of the four are undocumented, and were settled by probing the build rather than reading about
  it. `web::tests::no_alpine_expression_needs_more_than_the_csp_build_can_parse` fails the build if
  any returns — which matters more than most guards here, because a spread produces **no error at
  all**: the loop simply renders nothing, the same silent shape that once shipped a chart with
  thirty days of data and no bars.
- **`style-src` does not admit `'unsafe-inline'` either.** An injected `<style>` element is not
  applied. Alpine writes `style` *attributes* for `x-show` and `:style`, and those alone are
  admitted, by `style-src-attr 'unsafe-inline'`; the one inline stylesheet, the `[x-cloak]` rule,
  lives in `assets/app.css`. That needs a browser from 2022 or later (Firefox 108, Chrome 75, Safari
  15.4): an older one falls back to `style-src 'self'` and draws the report's bars and the usage
  timeline without their sizes, which Alpine sets as `style` attributes. Show and hide are not
  affected, since Alpine sets those through the element's style object.
- **What is still permitted, and why:** `style-src-attr` keeps `'unsafe-inline'`, for Alpine's
  `style` attributes.
  `connect-src` allows `api.github.com`, for the update check behind a button the parent presses;
  nothing contacts it otherwise.

### 6. Auditing / visibility
- Security-relevant events are appended as JSON lines to `audit.jsonl` in the ACL-hardened data
  dir (`src/audit.rs`): login success/failure with **source IP**, rate-limited attempts, and
  the sensitive actions — screenshot, process kill, shutdown, **lock**, curfew change, **rules
  change, password change (and failed attempts), logout, routine save/apply/delete, and each
  time-request submit/approve/deny** (the child submit is logged with its source IP). The parent
  reviews
  recent events in the dashboard's **Recent access** panel or via `GET /api/audit`. This turns an
  otherwise invisible access into something you can see — a login from an unfamiliar IP at an odd
  hour stands out.
- **The live view is logged as a session, not as frames.** A capture **a person asked for** — the
  *Take screenshot* button, **Expand**, or the overlay's *Refresh* — writes one `screenshot_taken`
  line each, because there are few of them and each is bounded by a human action. Frames the **live
  timer** fetched are counted instead and written as a single `live_view` line at most every five
  minutes, carrying the number of frames it stands for. That count is frames **delivered** to the
  parent — a frame a click superseded mid-flight was still captured on the child's PC and is not in
  it, because the request was already abandoned by the time the log was reached. Delivered is the
  measure this log wants, since the question is whether the screen was watched; it is spelled out
  because the word "frames" does not choose between the two on its own.
  <br>Note what the split is on: **who asked**, not how many pixels came back. It used to key on
  the tier, which worked only while the timer always requested small preview frames. It no longer
  does — a live frame now follows whichever view is on screen, so the timer requests
  full-resolution ones for as long as the full-size view is open. Had the audit kept keying on
  tier, opening that view would have turned a coalesced line into roughly 1,800 individual rows an
  hour at the fastest cadence a parent can select: the exact failure below, arriving through the
  other tier. The request now says which it is and the log believes the request rather than
  inferring it.
  <br>**The log therefore trusts the caller on this one point, so here is what that is worth.**
  Anyone who can reach this endpoint already holds a signed-in parent session — the same session
  that can watch the screen, kill processes and change the password — so the question is not
  whether they get in, but what lying buys them once they are. Marking every capture as
  timer-driven makes deliberate screenshots counted rather than listed one by one. It cannot
  suppress the record: a `live_view` line still appears carrying the frame count, and no other
  audit event is affected. The worst a lie achieves is that "looked closely eleven times" reads as
  "watched for an hour" — detail lost inside an event that is still recorded, not a way to watch
  unobserved. Nor is this new: `tier` was equally caller-supplied, and sending `tier=preview`
  bought exactly the same coalescing before.
  <br>This is a **security** property rather than a tidiness one. At the old cadence a per-frame
  line was 1,200 rows an hour; `audit.jsonl` rotates at 2 MiB and keeps exactly one backup, so
  roughly 57 hours of live viewing would evict the entire security history — every login, every
  kill, every password change — to make room for a timer. Live frames are the only audit event a
  *clock* drives, which is what coalescing answers. They were not the only event whose volume
  nothing bounded: `auth_failure` is written once per wrong password by a caller who has presented
  no credential at all, and it is handled separately below. The coalesced
  line is also the more useful record: it says the screen was watched for forty minutes and looked
  at closely five times, rather than repeating one sentence 1,200 times.
- **The two events an unauthenticated caller can provoke live in their own file.**
  `auth_failure` and `pair_failed` are written for someone who has presented no session, no
  password and no code, at whatever rate the limiters allow — five a minute per source address for
  the first, and a home LAN lets one machine hold many addresses. Sharing one 2 MiB ring with the
  parent's history meant the cheapest event in the system could evict the most valuable one:
  measured, four hundred wrong passwords removed a recorded `lock_issued` from `GET /api/audit`,
  the parent's only view of the log. Those two now append to `auth_attempts.jsonl`, which rotates
  on its own budget, and `GET /api/audit` reads both with a separate row budget each — so a
  guessing run can destroy attempt history and nothing else, and cannot push the parent's actions
  off the page either.
  <br>**Partitioned rather than thinned, deliberately.** The cheaper fix is to write fewer lines —
  coalesce the failures, or record only the lockout. OWASP ASVS 5.0 **16.3.1** forbids that: all
  authentication operations are logged, successful and unsuccessful alike, because failed attempts
  are the early indicator of credential stuffing and password spraying. **16.4.2** requires that
  logs cannot be modified, and an attacker evicting entries is modifying them; the Logging Cheat
  Sheet names the shape directly — *an attacker uses one log entry to destroy other log entries*.
  Keeping every attempt and denying it the power to evict meets both. The residual is stated
  plainly: an attacker who already **has** a session can still flood the action log through any
  parent endpoint, which no partition fixes and which the tamper model already treats as lost.
  <br>Which events sit on which side is a list in `src/audit.rs`, not a convention, and
  `tests/audit_partition.rs` fails when a new `audit.record` call site appears that nobody has
  classified.
- Further append-only logs live beside it with independent retention: `usage.jsonl` (usage
  history — session edges, countdowns, enforcement actions — read-only via `GET /api/usage`),
  `screentime.jsonl` (one rollup row per completed day, read-only via `GET /api/screentime`, which
  reads today's row from the `usage_state.json` sidecar below; kept
  in its own file so the higher-volume events in `usage.jsonl` cannot rotate the daily history
  away, whether that volume is incidental or deliberately generated),
  `time_requests.jsonl` (the event-sourced approval queue; rows from before today are deleted when
  the service starts and after each midnight, the child's written reasons with them), and `time_codes.jsonl` (issued/
  redeemed time codes). A small `usage_state.json` sidecar holds the rules enforcer's running
  daily tally so a mid-day reboot doesn't reset the budget. It is saved on the enforcer's 30-second
  tick whenever the tally changed, which **bounds what a hostile reboot can win at under half a
  minute** — less than the reboot itself costs, so cutting the power is not a way to buy screen
  time. That bound is the reason the interval is short; a longer one would turn "reboot, gain the
  interval, repeat" into a real bypass. (Ticks where the tally didn't change — a locked or
  signed-out session accrues nothing — write nothing, which is a cost saving only and doesn't move the bound.) The security audit log records
  `time_code_issued` (minutes only — never the code) and `time_code_redeemed` (with source IP).
  All of these inherit the data dir's SYSTEM+Administrators-only ACL, and none contains secrets
  (no password, cookie, or hash).
- **Crash-safe writes.** `config.json` and the `usage_state.json` tally are written atomically
  (temp file → `fsync` → rename), so a power cut mid-write can't leave a truncated file. This
  matters most for `config.json`: a corrupt config would stop the service from starting and lock
  the parent out until reinstall.

---

## Pairing tokens (`GET /p/{token}`)

`install` and `nestwatch pair` print a QR whose URL grants a logged-in session when opened — so
the parent can reach the dashboard from a phone without typing an IP address or a passphrase.
This is deliberately a **password bypass**, so it's bounded tightly:

- **Drawn from the OS.** `token::random` fills its bytes with `getrandom`, which on Windows 10 and
  later is `ProcessPrng` — Microsoft's documented primary interface to the user-mode per-processor
  PRNGs. Named here because every bound below is only as good as this: the 80-bit claim, the
  single-use rule and the rate limit all assume the token was unguessable to begin with. Failure of
  that source is treated as fatal rather than fallen back from, since the fallback would be a
  predictable token. (Until the `argon2 0.6` upgrade this came through
  `argon2::password_hash::rand_core` — the same OS generator, reached via the deprecated
  `RtlGenRandom` wrapper, three crates from anything that documented a backend.)
- **Single-use.** Redeeming unlinks the token file; `remove_file` is the atomic step, so of two
  concurrent scans exactly one can win.
- **Short-lived.** 15 minutes, then it's refused *and* deleted.
- **Only a hash is stored.** `pairing.json` holds a SHA-256, never the token, so reading the file
  (which needs SYSTEM/Administrators anyway) doesn't yield a usable token.
- **One at a time.** Minting overwrites any pending token, so `pair` can't leave two live QRs.
- **LAN-gated and throttled.** Same `require_lan_peer` layer as everything else, and a wrong
  token counts against the *same* per-IP login limiter — so the 80-bit token can't be ground at
  speed. It always redirects to `/`, never revealing whether a pairing is pending.
- **Not left behind.** `uninstall` clears any pending token.

**Uninstall is verified, not assumed.** Removal is a security property here, not just tidiness: a
service that survives an uninstall is a monitoring capability the parent believes they removed.
`uninstall` therefore checks its own end state rather than each step — the service registration is
re-queried after deletion (Windows only *marks* a service for deletion, and an open Services
console keeps the record alive), the firewall rule is confirmed gone (deleting it is best-effort by
design, so a failure was previously silent), and any resident helper is terminated first because a
running executable holds its own image open. Anything that survives makes the command exit non-zero
and names it. It cannot report success on a partial removal.

**The residual risk, stated plainly:** the QR is displayed on a console *on the child's own PC*.
For those 15 minutes, someone standing at that screen could photograph and use it. The mitigation
is procedural — scan it yourself while you're at the machine, which consumes it immediately — and
the exposure is no worse than the elevated console session the install already required. If you'd
rather not have the window at all, ignore the QR and sign in with the password; the token simply
expires unused.

## The child's unauthenticated surfaces (by design)

Four routes are reachable **without a login**, by design, so the child can act from their own
(non-parent) session — they sit on the outer router, *before* `require_auth`:

- `GET /ask` — the child's page: how much time they have left, plus request/redeem forms.
- `GET /status` — what that page shows. Deliberately narrow: `limited`, `budget_mins`, `used_mins`,
  `remaining_mins`, the page's language, the child's own last seven totals, how often the screen was
  looked at today, and where their newest request of today stands — no blocklist, no per-app limits,
  no app groups, no curfew window, no reasons and nothing about any other request. A child is entitled to know their own limit; they
  are not entitled to a map of the rules to plan around. Rate-limited (30/min/IP) because each
  call reads a file on the shared blocking pool. There's a test asserting the response contains
  none of the rule fields.
- `POST /time-request` — submits `{minutes, reason}` to the parent's approval queue.
- `POST /redeem-code` — cashes in a parent-issued time code (see below).

(`GET /p/{token}` is also unauthenticated, but it's parent-facing — see *Pairing tokens* above.)

This is **not** a hole in the "everything is auth-gated" model, because each surface is bounded
on every axis:

- **LAN-gated** by the same `require_lan_peer` outer layer as the controls (`src/server.rs`) —
  an off-LAN client gets `403` here too.
- **Rate-limited** by *separate* per-IP `SubmitLimiter`s (`src/timereq.rs`, 5/min/IP) — one for
  requests, one for redemptions — that count **every** call (unlike the login limiter, which
  counts only failures), so a child can neither flood the parent's queue nor rapidly guess codes.
- **Size-limited** to 8 KiB each (`server::CHILD_BODY_LIMIT`), because the limiters above cap how
  *often* these can be called and say nothing about how *large* each one may be. axum's default is
  2 MB, which is the right order for a route only the parent can reach and the wrong one for these
  two — the product it permits is megabytes of parsing per minute from a caller who has not signed
  in. 8 KiB is derived from the markup rather than picked: `ask.html` caps the reason at 200
  characters and the code at 12, so the largest honest body is about 1.2 KiB in the worst encoding.
- **Request is powerless on its own**: `POST /time-request` only *enqueues a request*. The
  answer says whether it joined the queue (`queued`) and nothing else about it, so a child whose
  request found no room is not told it was sent. No screen time is granted until the **parent
  approves it** (`POST /api/time-requests/{id}/approve`), for the minutes asked or an amount the
  parent picks. Input is bounded (1–240 minutes, asked or given; reason truncated to 200 chars; at
  most 5 pending requests). A request ends at midnight: approving pays
  into today, so one from another day can no longer be approved.

### Time codes (`POST /redeem-code`)

A time code *does* grant screen time without a live parent action — that's the point (leave a
code for when you're away). It's safe because:

- **The code is the capability, and it's expensive to guess.** Codes are 6 Crockford-base32
  characters — 1,073,741,824 combinations — from the OS CSPRNG. **The throttle is what makes this
  expensive, not the length.** At the 5/min per-IP rate limit, guessing one takes on the order of
  400 years with a single code outstanding, and about 8 years even at the 50-code cap. The alphabet
  omits `I`, `L`, `O` and `U`, so there is no character a child can mistype into a different valid
  code.
  <br>**Read those two figures as per source address, because that is what the limiter counts.**
  This bullet used to open "and it's unguessable" and call the throttle what makes it *safe*. The
  arithmetic behind both numbers is correct and always was, but it answers a question about one
  attacker at one address: the rate limiter keys on the peer IP alone, and the LAN allowlist admits
  every RFC1918 address. A device on your network whose addressing its owner controls therefore
  collects a fresh 5-per-minute quota for each address it binds, and at the 50-code cap a hundred
  of them bring eight years down to roughly a month. The PC itself no longer can: since 2026-10-05
  every loopback address counts as one source (`security::throttle_key`), where before a program
  on the PC collected a fresh quota from each of 127.0.0.0/8 without touching the network at all.
  <br>**What answers that today is visibility, not a lower rate.** Every refused submission is
  counted and shown on the dashboard's *Refused today* card, so a code being worked on looks
  different from a quiet week — which, until this was added, it did not: a wrong password writes
  `auth_failure` to the audit log, and a wrong code wrote nothing anywhere. A **global** ceiling
  across all addresses is the obvious next control and is deliberately not built yet; the trade-off
  is recorded in `docs/OPEN-FINDINGS.md`, because a shared ceiling that refuses also decides what a
  legitimately issued code does while it is spent.
  <br>Shortened from eight on 2026-08-26, which is a factor of 1,024 in combinations and no
  meaningful change in feasibility — a code has to be read off a note and retyped by a child, and
  the rate limit was always the binding constraint. Two consequences worth stating plainly: the
  redeem throttle and this length are now **one decision**, so loosening the limiter means
  revisiting the length with it; and the margin is thinnest in the corner where a household leaves
  many codes outstanding at once, since guessing scales with how many are live.
- **The parent hands the code over deliberately** — there's no interception threat; the parent
  chooses when and to whom to give it.
- **Single-use and bounded**: each code is worth 1–240 minutes, is consumed on first redemption
  (event-sourced `redeemed` line), and at most 50 can be outstanding.
- **Plaintext codes never leave the ACL'd data dir** (SYSTEM+Administrators only), so the child
  can't read the list; they're deliberately **not** written to the audit log either.
- **Minimal feedback**: redemption returns only `{ok, minutes}` on success or `{ok:false}` on a
  bad code — no other state.

Net: at worst, any LAN device can add up to 5 pending lines to a queue the parent reviews, or
redeem a code the parent already chose to hand out — it cannot see or change anything sensitive.
Sustained guessing is the one case this does not simply absorb, and the answer to it is that the
parent is now told it is happening.

---

## How to verify your install is sound

1. **The binary itself, before you run it.** It will run as SYSTEM, so this comes first:
   ```powershell
   Get-FileHash nestwatch.exe -Algorithm SHA256 | Format-List   # match the .sha256 file
   gh attestation verify nestwatch.exe --repo emrecdr/nestwatch
   ```
   The hash detects a corrupted download and nothing more — it is published by the same workflow
   as the file, so anyone able to publish a release could publish a matching hash. The
   attestation is the one that establishes origin. See *Supply chain* below.
2. **Cert fingerprint** — the first time a browser warns, compare its certificate SHA-256 to
   the fingerprint `install` printed. They must match; if they don't, you may be talking to an
   impostor on the network.
3. **Firewall** — the network profile on the PC must be **Private** (not Public) for the
   LocalSubnet rule to apply. `install` warns if it couldn't add or read back the rule; heed
   that warning (the app-layer allowlist still protects you, but the firewall is the outer
   layer).
4. **Administrators** — know whether the child's Windows account is one (`doctor` lists them). A
   standard account is the stronger setup; if the child is an administrator, the service lock and
   the password gate raise the bar against one who is not determined, and the
   [README's *Tamper-resistance — and its limits*](../README.md#tamper-resistance--and-its-limits) lists what they do not stop.
5. **Run `nestwatch doctor`** — it checks all of the above that can be checked automatically (the
   service and whether it is locked, the listening port, the firewall rule and its scope, the
   network profile, certificate expiry, whether anything is actually being enforced, and who the
   local administrators are) and
   prints a fix under anything wrong. Run it elevated: the data directory is locked to
   Administrators, so an ordinary console can't read the config or certificate and those checks
   are reported as unknown rather than guessed at.
6. **Access log** — after logging in, open **Recent access** and confirm you only see your own
   sign-ins.
7. **Child page** — open `https://<this-pc>:<port>/ask` and confirm it shows your child their own
   information and nothing else. There are four sections and there should be no others: **Your
   screen time**, **Your last 7 days**, **Ask for more time**, and **Have a code?**. What must
   *not* be there is anything that acts on this PC or reports on anyone else — no screenshot, no
   list of running apps, no kill or shutdown control, no settings, and nothing about another
   person's activity.
   <br>**This item used to say the page shows "only the request form: no controls, no screen, no
   data".** That stopped being true when the page grew a week of the child's own totals and a count
   of how many times they were captured today. Both are deliberate: a child who can see their own
   usage is the design this tool argues for, and telling them when they were watched is the promise
   the yellow capture border already makes on the desktop. The checklist simply did not follow, and
   a verification step that describes the wrong page is one a parent ticks without reading.
   `tests/doc_claims.rs` now derives those four headings from `assets/ask.html`, so a fifth section
   fails the build until this line names it.

## What is recorded about the child, and what is not

The tally and the report answer "how long", and — since foreground tracking — "at what". This is
the most personal data the system holds, so it is worth stating exactly.

**Status: designed and built, never run.** The half of foreground tracking that touches Windows —
the watcher itself — has been compiled, linted and cross-checked, and has never executed on a real
machine. What follows describes what the code is written to record. Treat it as the design's
promise rather than an observation until
[WINDOWS-TESTING.md](WINDOWS-TESTING.md) has been walked through on the device.

**Recording starts at install, before any rule is set, and Pause is what stops it.** Worth stating
plainly, because it is the one part of this answer a parent is likely to guess wrong. The enforcer
has three modes (`Rules::tick_mode`), and two of them record:

| Enforcing toggle | Limits set | Recorded |
|---|---|---|
| On | any | process names, page titles, totals |
| On | none — a fresh install | the same |
| **Off (Paused)** | any | **nothing** |

So a household that installs Nestwatch and configures no limits at all is still building a daily
record of which apps were in front and which pages a browser was showing. That is deliberate — it
is what makes the report worth reading before anyone decides what to limit, and the dashboard says
"tracking only" in that state — but it means the decision to record is taken at install, not when
the first limit is set.

Pause is therefore a privacy control as much as an enforcement one: it leaves a **gap** in the
record rather than a quiet stretch. It was not always so. Until `tick_mode` split the two, "paused"
and "nothing configured yet" were one branch, and a fresh install discarded every sample it took
while `doctor` and the dashboard both reported that it was counting — the disclosure above was
accurate about what the code intended to record and wrong about what reached disk.

**Per-app foreground time records process names.** The watcher emits a `foreground::Sample`, whose
`apps` map is normalized process names (`"roblox.exe"`) to seconds. No path, no command line, no
document name.

**Browser time is recorded by page title, and that is a deliberate trade.** The same sample's
`pages` map holds the *page title* a browser window was showing — `"Roblox"` from
`"Roblox - Google Chrome"` — for the intervals when a browser was in front. This is more personal
than a process name and less than a browsing history:

- **It is stored as a title, never a URL and never a domain.** Nothing resolves, logs, or infers
  the address. Getting domains would mean writing browser policy into `HKLM` to disable each
  browser's own DNS resolver; that was considered and declined, because reconfiguring a child's
  browser belongs in front of a parent as a decision rather than inside an installer as a detail.
  Words on an app group (below) plan to *read* the address bar for matching, after a measurement on
  the device; until then the address is not read at all, and even then it is never stored.
- **It is capped at 40 titles per report** (`foreground::MAX_PAGES`), heaviest first, and capped
  again everywhere the figures come to rest. The cap exists because titles are the
  highest-cardinality thing here and arrive from a process running as the child — without it, a
  script retitling a window in a loop grows the tally file without bound. It also means the record
  is a summary of where the time went, not a log of everything opened.

  Two companion limits exist for the same reason, and are worth stating because the obvious bound
  is not sufficient on its own. Checks on *what the numbers may say* — no app can claim more
  seconds than the tick lasted, and the sum cannot either — say nothing about **how many** of them
  there may be, so an adversary simply switches axes: instead of one app claiming 9,000 seconds,
  ten thousand apps claiming one second each, every value individually plausible.
  - **`foreground::MAX_APPS` (200)** bounds the *count* of executables held in memory and stored
    for a day. Set far above any real machine, because it is a backstop against a forged report
    rather than a product decision. Without it the persisted tally grew to 6,000 invented names
    under test.
  - **`foreground::MAX_LINE` (1 MiB)** bounds a single line read from the watcher pipe. A writer
    that never sends a newline would otherwise take the SYSTEM service's memory with it, and that
    service is what enforces the rules. Sized from the largest line an *honest* watcher can
    produce (292,658 bytes, measured and pinned by a test), because a limit set too low discards
    real samples as if forged.

  In each case the heaviest entries survive, so a flood costs the flood: an app with real hours
  behind it outweighs any number of one-second forgeries.
- **It is expected to see private-browsing windows too**, because browsers do not suppress window
  titles there. Expected, not confirmed: this is one of the open questions in
  [FOREGROUND-TRACKING.md](FOREGROUND-TRACKING.md), and it has not been checked on a real browser.
  Worth knowing either way before assuming Incognito is unobserved — and worth telling your child,
  since this project is overt monitoring, not surveillance.
- **It is reported, and enforced only through words and `*` patterns a parent writes.** No daily
  budget, lock or shutdown is ever decided by a page title. The one exception is narrow and
  deliberate: a page whose title or address meets a group's word, or a `*` pattern in the blocklist
  or a per-app limit, **adds** time to that pool or is closed on sight, and once the pool is spent
  the child's own processes of the browser showing it are closed. No limit is ever *started* from
  page time: a limit set mid-day starts from the service's own count of what programs ran. The watcher runs inside the child's session, so a forged report can only spend his own
  time and close a browser he could close himself. See
  [WORDS-IN-GROUPS.md](WORDS-IN-GROUPS.md).

**Page visits are matched, never kept.** The sample's third map, `web`, holds seconds per
foreground browser *visit*: the browser's executable, the page title and the address, keyed
`exe\ntitle\naddress`. The address is empty today and stays empty until reading it passes its
measurement. The service holds the map for one tick, matches it against group words, and drops it.
It is never written to `usage_state.json`, the rollup, the audit log or a tracing log, and no API
serves it. It is bounded exactly like `pages`: 40 entries, seconds capped at the tick, keys capped
in length.

`tests/privacy.rs` pins the shape of what is emitted: process names, page titles and page visits
keyed to second counts, and nothing else. A new field fails it, so the paragraphs above cannot drift
from the code without somebody noticing. That a visit's address never reaches the stored day,
the Today card or the history row is pinned beside the code that would have to change for it to:
`rules.rs`'s `a_visits_address_never_reaches_the_stored_day`, and `tests/enforcer_words.rs` after a
real loop tick.

**Messages you send him are recorded, and they are the one thing here that is yours rather than
his.** `POST /api/message` writes an audit line carrying the text you sent and whether the machine
showed it. That is a deliberate choice rather than an oversight: they are your own words in your own
log, bounded at `api::MAX_MESSAGE_CHARS`, written at the pace of somebody typing, and the question
*what did I say to him on Tuesday* is one this file should be able to answer. It does mean the audit
log — which `GET /api/export` and `GET /api/audit` both carry off the machine — now contains
household conversation as well as security events. Nothing he writes is recorded, because there is
no reply channel to record.

**A forwarded StudyGo session, if a parent set up a probe.** `POST /api/providers/{name}/secret`
stores whatever the phone (or the parent) deposits — for StudyGo, the child's own session token,
good for roughly ten days — as a file under `secrets/` in the ACL-locked data dir. It is never
written into `config.json`, so neither `/api/policy` nor `/api/export` carries it; nothing
authenticated can read it back, and the registry lists only *when* it was deposited; it is forgotten
by a `null` deposit and by uninstalling the provider. It is handed to the probe on stdin, never on a
command line, and the probe runs as the child — whose own account it is, and who already holds that
session in his browser, so the process exposes nothing to him he does not have.

**Two Windows APIs the dependency list makes look worse than they are.** `Cargo.toml` enables
`Win32_UI_Accessibility` and `Win32_UI_Input_KeyboardAndMouse`, both of which sound like the
keylogging this project refuses. They are:

- `SetWinEventHook` (Accessibility) — a notification when the *foreground window changes*. It
  reports which window came to the front, not anything inside it.
- `GetLastInputInfo` (KeyboardAndMouse) — the timestamp of the last input, used to tell "at the
  keyboard" from "away from it". It reports **how long ago** something was pressed, and cannot
  report what: the API returns a tick count and nothing else. Microsoft scopes it to the calling
  session, so it says nothing about other users either.

Neither installs a keyboard hook, and nothing anywhere reads key state. The design reasoning is in
[FOREGROUND-TRACKING.md](FOREGROUND-TRACKING.md); this section exists so the answer is also where
someone checking the privacy claim will look.

## Taking the settings off the machine (`GET`/`POST /api/policy`)

The companion to the history export below, and it is a **write** endpoint, so what it refuses
matters more than what it carries.

- **Behind `require_auth`**, like everything else under `/api`. Both directions are audited
  (`policy_exported` / `policy_imported`), and the import line records the version the file came
  from and what it contained.
- **The exported file holds no secret and nothing machine-specific.** Not the password hash, the
  port, the certificate's names, today's granted minutes, or the trusted-clock anchor. The anchor
  is the load-bearing exclusion: importing another machine's `tz_zone` / `tz_offset_mins` would
  leave this enforcer comparing against a zone the PC is not in, which is the same two-hour
  evening a substituted time zone would buy. Re-anchoring stays its own authenticated action that
  reads the machine (`POST /api/re-anchor`).
- **A document cannot suppress bedtime.** `Curfew::extra_until` — the "later bedtime tonight"
  grant — lives *inside* `Curfew`, so it cannot be excluded by leaving a field out of the exported
  shape. It is cleared on the way out and taken from the live config on the way in, so a
  hand-edited file carrying an instant far in the future switches nothing off.
- **A document cannot resume paused enforcement.** The pause toggle is preserved from the live
  config, matching what applying a saved routine already does.
- **All-or-nothing.** The whole document is validated through the same `validate` calls the live
  editors use before any of it is applied, so a rejected restore leaves the household on the setup
  it had rather than on half of two.
- A file that is not a settings file — the history export, say, which sits beside it in a downloads
  folder — is refused rather than read as an empty setup that would wipe everything and report
  success.

## Taking the data off the machine (`GET /api/export`)

The history lives in JSONL inside a data directory `install` ACL-locks to SYSTEM and
Administrators, which is what stops the child reading it — and, until this endpoint existed, also
stopped the parent. `uninstall --purge` deletes all of it irreversibly and offered no way to keep a
copy first.

- **It is the same prize as everything else above**, not a wider one: an authenticated session could
  already read every day of history through `GET /api/screentime`, one day, week or month at a
  time. This makes it one file instead of many requests. It adds convenience for the attacker who
  already won, and it changes nothing about who can reach it — same `require_auth`, same LAN gate,
  same origin check, same `Cache-Control: no-store`.
- **It is audited**, one line per call. Unlike the capture timer, nothing can reach this in a loop,
  so a line each is right and cannot evict the log.
- **It is verbatim.** Rows are returned exactly as stored — duplicate dates preserved, nothing
  reconciled or filtered. An export that quietly tidies is one you cannot check the tool against,
  and checking the tool against its own claims is the point of publishing this document.
- **It cannot recover what rotation already deleted.** There is no retention policy, only rotation:
  each log keeps two generations of 2 MiB and the older is discarded. That cap is a fact; how many
  days it buys is a *model* — it depends on how many apps and pages the child uses, since that sets
  the size of a daily row. Independent estimates put it in the decades for light use and around two
  to three years for a child hitting the 40-page cap daily, differing by ~40% on assumed name
  lengths alone. Nothing warns a parent when the oldest days fall off.

## Outbound connections

There are none from the monitored PC. It listens on one port and contacts nothing — no update
check, no telemetry, no licence call, no crash reporting. `src/` contains no HTTP client; the only
outgoing socket anywhere is `doctor`'s probe of `127.0.0.1` to confirm the service bound its port.
A test pins this by asserting the Content-Security-Policy names exactly one external host and that
`default-src` stays `'none'`.

**One opt-in exception, and it is not the service.** A parent who names a *probe* for an integration
(*Check from this PC* on the Integrations card) asks this machine to run that program on a schedule,
**as the child**, from the program directory he cannot write to, with the session the phone forwarded.
That program contacts the provider — StudyGo, for the one it was built for — under the child's own
account, at most once per configured interval (five minutes at the least), and only while he is signed
in and has not already earned the day's ceiling. The service itself still contacts nothing, `src/`
still has no HTTP client, and a household that names no probe is exactly where it was before this
paragraph existed. [PLUGIN-SYSTEM.md](PLUGIN-SYSTEM.md) records why the request is made by a
child-context process rather than by the service, what bounds a probe that lies, and that the Windows
launch has never executed.

That one host is `api.github.com`, and the distinction matters: it is reachable **from the
dashboard page**, which runs in the parent's browser on the parent's own device. The button that
uses it ("check for a newer version") fetches the release list from *there*, not from the child's
PC. Nothing is requested on page load, so opening the dashboard contacts nobody, and declining to
press it leaves the behaviour exactly as before.

Why it was not built the obvious way: a version check *in the service* would have the monitored
machine contact GitHub, revealing the household's address and roughly when that PC is awake — a
presence signal about a child's computer, sent to a third party, for a convenience. The
information is the same either way; the difference is which machine is observable, and that is
the whole claim.

There is no auto-updater either, for a separate reason: it would be a path that writes an
executable and runs it as SYSTEM, which is a component class with a poor record — including an
unauthenticated RCE as SYSTEM in Microsoft's own WSUS (CVE-2025-59287) and several local
privilege-escalation flaws worded as *an authorised local attacker elevates privileges*, which
describes the child on this machine. [REMOTE-UPDATE.md](REMOTE-UPDATE.md) covers installing a new
build over the network instead, and why the usual home-network remoting advice (NTLM over WinRM
HTTP with `TrustedHosts`) is specifically unsafe against an adversary who is already on the LAN.

## Supply chain

Every layer above assumes the program running is this program, built from this source. That
assumption is the one thing no runtime control can check, so it is established at build time.

- **Releases carry a signed build-provenance attestation** (SLSA v1, via `actions/attest`),
  binding the exact artifact to this repository, this workflow and this commit. Verified with
  `gh attestation verify nestwatch.exe --repo emrecdr/nestwatch`. It fails closed: the lookup is
  keyed on the file's own digest, so a modified binary is not a signature that fails to match —
  it is a file GitHub was never asked to sign, and there is nothing to forge.
- **The published `.sha256` is not a substitute.** It is generated by the same workflow that
  publishes the binary, so it proves the download was not corrupted in transit and nothing about
  where the file came from. Both are listed in the install guide; only one establishes origin.
- **Dependencies are gated on every push and once a week**, not at release time: `cargo deny
  check advisories sources licenses bans`, resolved against the shipped Windows target so the
  check can be blocking with no ignore list. The licence allow-list excludes GPL/AGPL/LGPL, which
  is what keeps the dependency tree compatible with the MIT licence this ships under.
- **The weekly run exists because the push-triggered one cannot see time passing.** An advisory
  published against a version already pinned changes nothing in the repository, so nothing
  triggers and nothing runs. For a tool installed once and then left alone for months, that made
  the detection window "however long since the last push".
- **Every third-party action is pinned to a commit, not a tag.** The rule used to be narrower —
  pin the ones that *hold* something: the one that executes downloaded binaries, the one that can
  publish releases, the one that holds the signing identity. That reading missed the release job.
  `dtolnay/rust-toolchain`, `Swatinem/rust-cache` and `ilammy/setup-nasm` hold nothing, but they
  used to run **before `cargo build`** in the job that carried `id-token: write` and
  `attestations: write`. Whoever could move one of those tags could edit the source tree between
  checkout and build, and `actions/attest` would then sign the result — truthfully, because it
  really was produced by this workflow from this commit. **Provenance attests to the build, not to
  the integrity of the build's inputs**, so `gh attestation verify` would have passed on the
  parent's machine. The rule is now positional rather than by role: anything third-party running in
  a job that builds or signs the artifact is pinned to a full commit SHA. `actions/*` stay on tags —
  GitHub controls the tag and the runner alike, so trusting a tag there is not a separate decision
  from using Actions at all. Enforced by `tests/workflow_pins.rs`, because a workflow is not
  compiled, not linted, and otherwise only exercised by cutting a release.
- **Building and signing are separate jobs, and that is the control the pinning backs up.** Pinning
  narrows *who* can inject a build step; separation removes what an injected build step can reach.
  `release.yml` runs `build` with `permissions: contents: read` and nothing else — no signing
  identity exists in that job to steal — and hands the artifact to `publish`, which holds
  `id-token: write`, runs no compiler, and executes no third-party action other than the two
  SHA-pinned ones that attest and upload. This is what SLSA calls Build L3: the user-defined build
  steps (the data plane) are isolated from provenance generation (the control plane), so a
  compromised dependency or build script cannot forge provenance even if it fully controls the
  build. The second half is enforced too — `the_signing_job_runs_no_build_step` fails if a compile
  step reappears beside the signing identity.
- **Pinning is paired with Dependabot**, because a pinned commit never moves on its own,
  including past an advisory. The pin removes the moved-tag risk; the updates stop it becoming
  a frozen one. Dependabot **alerts** and **automated security fixes** are both enabled on the
  repository, so an advisory opens a pull request by itself — and that pull request runs the gate
  above immediately, which is the fast path. The weekly schedule is the backstop for whatever
  that misses.
- **A CycloneDX SBOM is attested to the same binary**, because provenance and an SBOM answer
  different questions and only one of them was covered. Provenance says *this .exe came from this
  workflow at this commit*; it says nothing about what is inside. Rust strips dependency metadata
  at link time, so a parent holding an installed binary could not determine whether it contains a
  crate disclosed after they installed it, short of rebuilding it themselves. `cargo deny` does not
  close that gap either — it gates the builds we run, not the artifact somebody is already running.
  Generated for `x86_64-pc-windows-msvc` rather than the host, for the same reason `deny.toml`
  resolves against that target: the graph differs per platform, and a host SBOM would describe a
  binary nobody ships. Attested rather than merely uploaded, because a loose file beside a download
  proves nothing — the argument the checksum bullet already makes.
  <br>Verify with `gh attestation verify nestwatch.exe --repo emrecdr/nestwatch --predicate-type
  https://cyclonedx.org/bom`.
- **Not claimed:** the binary is not code-signed with an Authenticode certificate, so Windows
  SmartScreen will warn on first run and the file needs unblocking. Buying a signing certificate
  for a tool with one user is not proportionate — the attestation is the stronger check anyway,
  and it is free.
  <br>**The cost half of that reasoning is now out of date and the decision is worth re-taking.**
  It was written when signing meant an OV/EV certificate at a few hundred euro a year. Microsoft's
  Azure Artifact Signing (formerly Trusted Signing) reached general availability in April 2026 at
  from $9.99/month with effectively unlimited signings and a documented GitHub Actions path, which
  is a different order of expense. Two caveats keep this a decision rather than an obvious yes:
  individual sign-up is limited to the US and Canada — EU eligibility is for *organisations*, so it
  turns on whether this ships under an entity — and signing does not grant SmartScreen trust
  immediately; publisher reputation accrues across consecutively signed releases, so the benefit
  starts late and only if every subsequent release carries it. Unchanged is that the attestation
  remains the stronger check for anyone who runs it; what signing buys is the check Windows makes
  on the parent's behalf, before they choose to trust anything.

## Resisting the child's own privileges

Tamper resistance against a standard user is mostly the SYSTEM service + ACLs described in the
README. One case needed its own defense, because Windows grants the privilege by default:

- **Changing the time zone** (`SeTimeZonePrivilege`) is granted to the **Users** group with no UAC
  prompt. Every time-based decision here — when the daily budget resets, whether the curfew window
  is open — read the OS clock, so flipping between two zones a day apart reset the day's tally on
  every flip (repeatable every 30 seconds) and moved wall time out of the curfew window, which
  makes the enforcer *cancel* a pending shutdown.
- Time is now anchored to **UTC** — which that privilege cannot move; changing the clock itself
  needs `SeSystemtimePrivilege`, which standard users don't hold — plus an offset recorded at
  install (`tz_offset_mins`).
- **The offset check alone was not enough, and this bullet used to say it was.** It read: "induced
  drift is bounded at one hour and can't be walked forward." Both halves are true and the
  conclusion drawn from them was not. The window is measured from the *anchor*, but true local time
  also leaves the anchor by an hour every summer, so the two add. An install anchored in winter
  could be pushed **two hours** in summer by selecting UTC — moving a 21:00 curfew to 23:00, every
  night, from a settings page that raises no prompt. Nor could the window simply be narrowed: an
  hour of slack is exactly what a real DST transition needs.
- **What closed it: comparing the zone, not the offset** (`tz_zone`). An offset is the *output* of
  a zone plus a date, and two zones share an output for half the year — Amsterdam in winter and
  London in summer are both `+60` — which is the ambiguity the substitution lived in. The zone
  identity is the *input*, and it is what the child actually changes. It is recorded at install and
  compared each tick: **matching** means the OS clock is believed outright (so DST is now exact
  rather than tolerated); **differing** means the zone was changed under us, and the service falls
  back to UTC plus the highest offset seen while the identity still matched — which follows the
  real DST excursion instead of freezing at the install-time offset. The identity includes the
  *adjust for DST automatically* flag, because unticking it moves the offset while leaving the zone
  name alone.
- **Where the old rule still applies:** a config written before `tz_zone` existed, and any
  non-Windows build, have no identity to compare and fall back to the offset tolerance exactly as
  before. Re-run `install` to record one.
- **Not yet verified on hardware.** The comparison logic is unit-tested on every platform, and the
  two-hour bypass has a regression test that reproduces it. The one Win32 call that reads the zone
  identity (`GetDynamicTimeZoneInformation`) is compile- and lint-verified for the Windows target
  but **has never executed** — see §E3 of `WINDOWS-TESTING.md`. If it fails at runtime it returns
  "cannot tell", which selects the old behaviour rather than a worse one.

### The refusals are now visible to the parent

Every defense above is silent by design: it declines the change and carries on, which is the right
behaviour and a poor report. The refusals went only to `tracing::warn!`, in a daily-rotated file
inside the ACL-hardened data directory — readable with an Administrator console on the child's PC,
which is the one place a parent checking from their phone is not. **The record existed exactly where
it could not be read.**

`refusals` counts three of them and the rules enforcer folds them into the day's tally each tick, so
they reach the dashboard and survive a reboot:

| Counted | Refused by | Privilege the child already has |
|---|---|---|
| A distinct clock change ignored | `clock::now` falling back to the anchor | `SeTimeZonePrivilege`, granted to **Users**, no UAC prompt |
| A second day rollover inside 12 h | `rules::accounting_day` | the same — this is what the zone flip was *for* |
| A cancelled shutdown, re-issued at once | both enforcers | `SeShutdownPrivilege`, so `shutdown /a` needs no settings screen at all |

Three properties are deliberate and each closes a way this could have gone wrong:

- **Counts, not events.** All three are child-paced and unbounded — a clock can be flipped on a
  timer, a shutdown cancelled again every thirty seconds. Appending a row per occurrence would hand
  the person being limited a way to rotate the security history out, which is the hazard
  `tests/audit_partition.rs` polices for the audit log and `O67` records for rotation generally. A
  counter cannot grow the file.
- **Not readable by `decide`.** The counts are report-only, like `foreground_secs`. A figure the
  child can drive must never be able to change what is enforced.
- **Facts, not accusations.** Each line says what this service did, not what anyone intended. A
  machine that genuinely crossed a time zone produces the identical count to one whose clock was
  moved on purpose, and the card does not pretend otherwise. That is also what makes it safe to show
  the child — the arrangement the research on monitoring finds actually survives.

**Not counted, deliberately:** an enforcer that stopped ticking. It might be tampering or it might
be a Windows update, and mixing "we blocked this" with "this looked odd" produces a warning nobody
reads. The dashboard's existing liveness banner still covers it as a live signal.
- Independently, the enforcer refuses more than one day rollover per 12 monotonic hours, so the
  tally survives even if the clock is wrong for some other reason.
- **The anchor is recorded at install time.** An install upgraded in place from before this existed
  has no anchor and falls back to plain local time; re-run `install` to anchor it. Deliberate:
  guessing an offset for a machine that may have genuinely moved would be worse than not guessing.

Two related enforcement gaps closed the same way — by not letting a dodged action reset the
enforcer's state: locking the screen (`Win+L`) no longer earns a fresh grace period, and a
`shutdown /a` no longer earns a fresh cancellable countdown (the re-issue has no delay).

- **System binaries are invoked by absolute path** (`src/syspath.rs`), never by bare name. Rust
  resolves a bare `"shutdown"` by searching **the directory of the current executable before
  `System32`** (it does not search the working directory). For the installed service that
  directory is `C:\Program Files\HostHealth\`, which is ACL-locked, so the service itself was
  never exposed. The reachable case was `install` and `doctor`, which run **elevated** from
  wherever the parent left `nestwatch.exe`: a `netsh.exe` or `icacls.exe` planted beside it in a
  child-writable folder (`C:\Users\Public\Downloads`, a shared folder, a USB stick) would have run
  as administrator. Resolving through `GetSystemDirectoryW` removes the search entirely rather
  than relying on which folders happen not to be writable.

## Residual risks (honest limits)

- **Self-signed MITM** if the fingerprint is never verified (see §2).
- **A device that has the Wi-Fi password is "on the LAN."** The allowlist scopes to the local
  network, not to specific devices; the password is what gates control from there, so use a
  strong one.
- **The child's `/ask` / `/time-request` endpoint is reachable without a login** — intentionally,
  so the child can request time. It is LAN-gated, rate-limited (5/min/IP), input-bounded, says
  only whether the request joined the queue, and grants nothing without parent approval. The residual
  exposure is that any LAN device can add up to 5 pending request lines to the queue; the parent
  simply denies spam, and what is left ends at midnight.
- **The app blocklist and per-app limits are evadable by renaming.** Matching is on the process
  image name, so copying `chrome.exe` to `notes.exe` in a writable folder escapes every app rule.
  This is inherent to name-based matching from user space: matching on full path or file hash
  raises the bar slightly but loses to a re-copy, and nothing short of kernel-level enforcement
  (AppLocker/WDAC by publisher or hash, or Microsoft Family Safety) actually closes it. Treat app
  rules as habit-shaping, and rely on the **daily budget and curfew** — which are not name-based —
  for limits that must hold. The README says the same thing to the parent.
- **Words on an app group reach only the signed-in user's processes** — the child's, as this tool
  assumes of whoever is at the console; a parent who signs in on that PC is the signed-in user for
  as long as that session is active. A word matches far more than an
  exact name: the service runs as SYSTEM and sees every process, so `win` would match
  `wininit.exe` and `winlogon.exe`, whose termination stops Windows. A word therefore matches only
  processes running under the signed-in user's account (`SystemControl::child_processes`, one
  `WTSEnumerateProcessesExW` call), never Nestwatch's own `host-health.exe`, and matches the name
  without `.exe`. That keeps a word away from anything whose closing stops Windows, but not from
  the few Windows programs that run under the user's own account (`sihost.exe`, `taskhostw.exe`,
  per-user `svchost.exe`). A built-in list of about thirty (`words::WINDOWS_PROGRAMS`) is skipped
  by name, as are the check programs configured on the Integrations card; anything the list misses
  is reached by a broad word, and the dashboard lists it under the field before anything is closed.
  The list under the field comes from `POST /api/rules/words-preview`, which runs that same rule
  on the same owner snapshot for a signed-in parent and changes nothing — it names programs, as
  the process panel already does. If the owner lookup fails, words match no program and close no
  browser. Words are
  evadable the same ways names are, plus two of their own: a mirror site whose address and title
  lack the word, and a browser outside the four the watcher knows. See
  [WORDS-IN-GROUPS.md](WORDS-IN-GROUPS.md).
- **Screen-time figures are per-machine, not per-account.** The tally follows whoever is at the
  console, so a parent signing in to do their own work adds to the child's totals. This is
  conservative for enforcement — it cannot be dodged by switching users — and misleading for the
  report, which says so on the card. Attributing per-account is possible (the console session's
  username is already read and discarded) but changes the `SystemControl` trait; tracked as O6.
- **Enforcement still counts an app while it is *running*, not while it is focused.** Focused
  minutes are now *measured* and reported alongside the running figure (see below), but nothing
  is enforced on them — beyond page time *adding* to a group pool that has words — and that is
  deliberate rather than unfinished: the watcher runs inside the
  child's own session, so a figure he can influence must never decide whether his PC locks. So an
  app left open in the background still consumes its per-app limit and its group's pool, which
  makes per-app limits impractical for anything that auto-starts. A usability limit rather than a
  bypass — and it pushes parents toward the total budget, which is the control that resists
  tampering best anyway.
- **Enforcement may not cover every way the machine can be started.** Whether it does is an open
  question about the specific device, not a settled property of this software, so do not assume a
  reboot cannot get around it. The specifics, the fix, and the check are tracked outside this
  public repository — see `docs/private/OPERATIONAL-FINDINGS.md`.
- **The data folder's ACL holds only while Windows is running, and this document used to say so
  without the qualifier.** Every claim here and in the README about the data directory being locked
  to SYSTEM + Administrators — including the one in the header of `src/jsonl.rs` — describes
  Windows adjudicating access. Start another operating system from a USB stick and NTFS is an
  ordinary filesystem; the ACL is a metadata field with nobody enforcing it. This is not the same
  as the "local administrator" line below: that adversary has a Windows account, and this one has
  none.
  <br>**What it costs is not mainly the password.** `config.json` holds an Argon2id hash at the
  OWASP floor §3 documents, and a strong password survives being copied. The sharper loss is the
  **TLS private key**: copy it and an impostor dashboard on your LAN presents the very fingerprint
  §2 told you to verify, which is the whole of trust-on-first-use here. Nothing rotates that key
  but re-running `install`. Cheaper still, `usage_state.json` can be edited offline to reset the
  day's tally, and the refusal counters cannot record it — nothing was *refused*, because the
  machine that would have refused was off.
  <br>**Full-disk encryption is the control that closes this**, and `doctor` now reports whether
  the system drive has it (BitLocker, or Device encryption on Windows Home). It is reported as a
  caution rather than a failure because it is a property of the machine: a Home edition without
  the hardware for Device Encryption cannot simply turn it on, and a warning nobody can act on is
  one they learn to skim past.
  <br>The check reads `Win32_EncryptableVolume.ProtectionStatus` — a number, not the localised
  text `manage-bde -status` prints, for the same reason the Administrators check queries a SID.
  **It has never run on Windows hardware**; the decision it feeds is unit-tested on every
  platform, and a query that fails reports "couldn't read" rather than "not encrypted".
- **The watcher pipe is bounded on every axis, and each bound had to be argued separately.** The
  helper reporting focused time runs inside the child's session, so `foreground.rs` treats its
  output as hostile: `MAX_LINE` caps a line, `clamp` caps the seconds any entry may claim,
  `MAX_PAGES`/`MAX_APPS` cap how many entries survive, and `MAX_KEY_CHARS` caps how long a key may
  be. The last of those was missing until it was measured: the only length limit lived inside the
  helper, and a forged line within the wire budget persisted 919,913 bytes from one tick — enough
  to rotate the screen-time history away in days. Bounding a count and a value is not the same as
  bounding a size, and the log this fed is the one holding the irreplaceable rows.
- **A stalled connection that never sends a byte is never reclaimed.** Everything else in that
  class now times out (see §1), but the zero-byte case sits above `hyper` in the protocol sniffing
  and no setting reaches it. Bounded and measured — ~42 KB and one handle each, ~690 MB for one
  machine's worth of ephemeral ports — and it costs an unauthenticated LAN device nothing but a
  loop. Enforcement is unaffected; what degrades is the parent's dashboard. See O81.
- **The certificate expires after 825 days and nothing renews it.** `install` regenerates it, so an
  install that is ever upgraded is fine; one left alone reaches the end and the browser then
  hard-fails, which means the dashboard is the thing that breaks. The dashboard now warns in its
  "at a glance" row for the last 30 days, alongside `doctor` and the service log, so the notice
  arrives while there is still a page to put it on. The fix is still manual: re-run `install`.
- **A wedged enforcer is reported but not repaired.** A panic restarts the service, but a tick that
  hangs leaves enforcement off until someone looks at the dashboard or runs `doctor`. See O4.
- **A determined local administrator on the PC** can defeat any of this — out of scope by design;
  the lock and the password gate only raise the bar. See the [README's *Tamper-resistance — and its limits*](../README.md#tamper-resistance--and-its-limits).
