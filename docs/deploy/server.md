# Run the web server

`borrow-checker serve` serves the ledger to browsers on your network. Until you
turn on [sign-in](#sign-in), anybody who reaches the port can read and change
the ledger: bind it only to an interface you trust (loopback, or a Tailscale
address), and never to a public interface. A [bearer token](#bearer-token) does
not change that.

## Build

```sh
mise run build:server
install -m 755 target/release/borrow-checker ~/.local/bin/
```

`cargo build --release -p bc-cli` alone embeds no web app unless `web/build/` is
already built. Without it every other command works, and `serve` refuses to
start. The build fails if `web/build/` holds the test pages that the browser
suite leaves there. `mise run //web:build` replaces them.

## Start

```sh
borrow-checker serve          # on this machine only: http://127.0.0.1:7171
borrow-checker serve --open   # the same, and opens it in your browser
```

Ctrl-C or SIGTERM stops it, once the commands in progress are done. The log goes
to stderr at level `info`. `-v` and `-q` change the level, and `RUST_LOG`
overrides both. `[cli] log` does not apply. A log that goes to a file or a pipe
has no colour codes. `serve` prints no result, so `--json`
changes nothing.

`--open` opens the loopback address when the server listens on every interface.
With [sign-in](#sign-in) on, it opens `public-url`. If no browser starts, the
server logs a warning and runs on.

## Configure

In the BorrowChecker config file:

```toml
[server]
bind = "100.64.0.10:7171"   # this host's Tailscale address
```

`--bind` overrides it, and `BC_SERVER__BIND` overrides the config file. The
database, backup directory and plugins come from the same config as the CLI.

`--db-path` and `BC_DB__PATH` pick another database, as for every command.

`serve` always serves the ledger on this machine. It ignores `BC_SERVER` and
`[remote] url`, and refuses `--server`.

Only one server may run against a database at a time. It locks a
`<db file name>.lock` file beside the database. A second server waits briefly
for the lock, then fails.

Other `borrow-checker` commands run beside the server. `borrow-checker restore`
refuses at once while the server runs. Stop the server first. It also refuses
if another command still has the ledger open after two seconds. Each command
holds a `<db file name>.open-lock` file beside the database until it exits.
Leave both lock files in place.

## Caching

Files under `/_app/immutable/` have a hash of their content in their names, and
browsers keep them for a year. Browsers ask for everything else again on each
load, so an upgrade shows on the next one. A tab left open across an upgrade
reloads itself when it needs a file that is gone, because the server answers
404 for it. A proxy that caches must keep both the `Cache-Control` header and
that 404.

## Request checks

The server refuses a request that another website could make through your
browser:

- **Host allowlist.** Every request, pages included, must name the server by
  an IP address, by `localhost`, by a hostname in `allowed-hosts`, or by the
  host of `public-url` when [sign-in](#sign-in) is on. Any other `Host`
  gets 403. A DNS-rebinding page points its own hostname at your server's
  address, so its requests carry that hostname and fail. Behind a reverse
  proxy, every `X-Forwarded-Host` entry must pass the same check.
- **Bearer token.** An RPC request or an [upload](#statement-uploads) with
  `Authorization: Bearer <token>` must carry the server's token, or one that it
  issued when sign-in is on. Any other token gets 401, even from the same
  origin. See [Bearer token](#bearer-token).
- **Session.** When sign-in is on, a request without a bearer token must come
  from a signed-in browser. Otherwise an RPC request or an upload gets 401, and a
  page redirects to sign-in.
- **Same origin.** An RPC request or an upload without a bearer token gets 403
  when its `Origin` matches neither its `Host` nor its `X-Forwarded-Host`. So
  does one marked `Sec-Fetch-Site: cross-site`.
- **Same version.** An RPC request or an upload whose `X-Contract-Hash` differs
  from the server's gets 409. Only a request with a bearer token must send the
  header.
- **JSON only.** An RPC request must send `Content-Type: application/json`.
  Anything else gets 415. A browser sends that content type to another site
  only after a CORS preflight. The server answers no preflight.

Every response also forbids other pages to frame it, with
`Content-Security-Policy: frame-ancestors 'none'`.

An RPC body or an uploaded file may hold up to 64 MiB. A larger one gets 413.

To reach the server by name, list the name without a scheme or port. For a
Tailscale MagicDNS name:

```toml
[server]
bind          = "100.64.0.10:7171"
allowed-hosts = ["ledger.example.ts.net"]
```

Tailscale Serve needs the same entry. It keeps the browser's `Host`, and
the server matches an `https://` `Origin` against it on port 443.

`BC_SERVER__ALLOWED_HOSTS` replaces the list with comma-separated names, for
example `BC_SERVER__ALLOWED_HOSTS=ledger.example.ts.net,ledger`.

## Sign-in

With `[server.auth]`, people sign in through an OpenID Connect provider such as
Keycloak, and the server refuses every request for data that has neither a
session nor a token:

```toml
[server.auth]
issuer             = "https://login.example.com/realms/home"
client-id          = "borrow-checker"
client-secret-file = "/run/secrets/borrow-checker-client-secret"
public-url         = "https://finance.example.com"
group              = "finance"
```

All five keys are required, and the server does not start without one of them.

| Key | Value |
| --- | --- |
| `issuer` | The provider's issuer URL, exactly as the provider reports it. It must be `https`, except on loopback |
| `client-id` | The client's ID at the provider |
| `client-secret-file` | A file that holds the client's secret and that the server can read. The path must be absolute, and `~` is not expanded |
| `public-url` | Where browsers reach the server, without a path. It must be `https`, except on loopback. Its host need not be in `allowed-hosts` |
| `group` | The group a person must belong to. The comparison is exact |

`BC_SERVER__AUTH__ISSUER`, `BC_SERVER__AUTH__CLIENT_ID` and so on override the
config file. `[server.auth]` cannot be combined with `[server] token`.

The server does not terminate TLS. Put it behind a reverse proxy that does, and
proxy every path to it. The proxy need not supply sign-in.

A sign-in finishes at `public-url`, so one that starts at another address moves
there first. The server compares the `Host` header with `public-url`. Have the
proxy keep the browser's `Host`, or every sign-in takes one redirect more.

### Set up Keycloak

Create a client in the realm:

1. Set the client ID to `client-id`, and turn on **Client authentication**, which
   makes the client confidential.
1. Leave **Standard flow** on, and turn every other flow off.
1. Set the valid redirect URI to `{public-url}/auth/callback`, for example
   `https://finance.example.com/auth/callback`.
1. Copy the secret from the **Credentials** tab into `client-secret-file`.
1. Add a **Group Membership** mapper to the client's dedicated scope, with the
   token claim name `groups`. Turn **Full group path** off, so that the claim
   says `finance` without a leading slash. Leave **Add to ID token** on.

The server contacts the provider only when somebody signs in. While the provider
is down, new sign-ins fail, and existing sessions and tokens keep working.

### What stays open

These answer without sign-in, and none of them holds ledger data:

- the web app's static files, except `index.html`
- the sign-in pages, `/auth/login`, `/auth/callback` and `/auth/signed-out`
- `/healthz`, which answers 200 while the server runs, for deployment checks
- `/auth/device` and `/auth/device/poll`, with which a computer asks to
  [sign in](#sign-in-a-computer)

The [request checks](#request-checks) still apply, so a health check must name an
allowed host.

### Sign in a computer

A computer without a browser session signs in with a code:

1. It asks the server for a login, and shows a code such as `WDJB-MJHT`.
1. A signed-in person looks the code up in their browser. They see the name the
   computer gave itself and the address it asked from, and approve or deny it.
1. The computer collects a login token that belongs to that person.

**Approve only a code that your own computer shows.** The token gives full
access to the ledger. The computer chooses its own name, so a familiar name
proves nothing.

The browser session that approved must still be live when the computer collects
the token. Signing out first, or ending every session, denies the login.

A code lasts 10 minutes and works once. After ten wrong codes in 10 minutes, a
person must wait before they try another. The server holds at most 100 logins at
a time, and a restart ends them.

The address is the last entry of `X-Forwarded-For` when the proxy connects from
loopback, so the proxy must add the client's address to that header. Otherwise it
is the address that connected to the server. For a server in a container behind a
proxy on the host, that is the address of the container network's bridge, such as
`172.17.0.1`, for every computer. The address is there to read. The server allows
and refuses nothing by it.

### Machine tokens

A machine token is for a program, such as a backup job. A signed-in person
creates it with a name and an expiry date. It has full access to the ledger, but
it cannot list, create or revoke tokens, or approve a computer. The server shows
a token once and cannot show it again.

On a computer that has [signed in](#use-the-cli-from-another-machine), create
one and write it to a file that only you may read:

```sh
export BC_SERVER=https://finance.example.com
(umask 077 && borrow-checker token create media-backup > media-backup.token)
```

The token lasts one year. `--expires` changes that, as in `--expires 90d`.

A job reads the token into `BC_TOKEN`. This crontab line takes a backup every
night, with the token file copied to the job's home directory and set to mode
`600`:

```sh
0 3 * * * BC_TOKEN="$(cat "$HOME/media-backup.token")" "$HOME/.local/bin/borrow-checker" --server https://finance.example.com backup
```

Do not put the token itself on the command line or in the crontab, where other
users of the machine could read it.

`borrow-checker token list` shows your tokens, and
`borrow-checker token revoke media-backup` revokes one, by its name or ID.

In the web app, the Access section of the settings lists your computers and
machine tokens. It revokes them, creates machine tokens and signs you out.

### How long access lasts

A browser session ends 7 days after sign-in, or when the person signs out.
Signing out of BorrowChecker does not sign them out of the provider.

**The server checks the group only at sign-in.** When somebody leaves the group,
or their account at the provider is disabled:

- their browser sessions last up to 7 days more
- their login tokens last for as long as they are used, and 30 days after that
- their machine tokens last until they expire

Removing BorrowChecker on the provider's applications page ends none of these.

To end all of them at once, run this on the server's own machine, as the user
who runs the server:

```sh
borrow-checker --server "" token revoke --user alex
```

The command names the auth file that it changes. If the server gets its database
from `--db-path` or `BC_DB__PATH`, for example in its systemd unit, give the
command the same one. Otherwise it may change another file and report success.
The server need not stop.

The name is the display name that the provider gave. `token list` shows only
people who have a token. When nobody has the name, the command lists the names
that it knows, each with its user ID.

Two users can have one name, for example after the issuer URL changes or an
account is created again at the provider. `--user` then ends nothing, and lists
each user's ID, issuer, and live sessions and tokens. End each one that belongs
to the person:

```sh
borrow-checker --server "" token revoke --user-id 3
```

### The auth file

Users, sessions and tokens are in `<db file name>.auth`, beside the database,
with its own `-wal` and `-shm` files. A ledger backup does not include it.
Exclude all three from backups of the machine too, because restoring them would
bring back revoked tokens. Losing them signs everybody out, and loses nothing
else. To sign everybody out on purpose, stop the server and delete all three.

On the server's own machine, `token list` and `token revoke` with no server
selected read this file, and cover everybody's tokens. `--db-path`, `BC_DB__PATH`
or the config file says which database it is beside.

## Bearer token

This section is about `[server] token`, which works only without
[`[server.auth]`](#sign-in).

A token identifies a client that is not a browser, such as a script on another
machine:

```toml
[server]
token = "example-only-generate-your-own"
```

Generate one with `openssl rand -hex 32`. It must be printable ASCII without
spaces, and an empty one stops the server from starting. `BC_SERVER__TOKEN`
overrides the config file. The file holds the token as plain text, so make it
readable only by you: `chmod 600 ~/.config/borrow-checker/config.toml`.

The token replaces only the same-origin check. The `Host` allowlist still
applies, and so does the JSON rule for RPC requests.

**The token does not lock the server.** The web UI sends none, so the server
still answers a request without one. Anybody who can reach the port can read
and change the ledger. The server logs a warning whenever it listens beyond
loopback, with or without a token. Only [sign-in](#sign-in) locks it.

A request with a token must also send `X-Contract-Hash`, the hash of the API
the client was built with. A missing or different hash gets 409. Install the
same version on both machines. In a checkout, the hash is in
`crates/bc-api/src/contract.sha256`:

```sh
curl http://100.64.0.10:7171/rpc/list_tags \
  -H "Authorization: Bearer $TOKEN" \
  -H "X-Contract-Hash: $(cat crates/bc-api/src/contract.sha256)" \
  -H 'Content-Type: application/json' -d '{}'
```

The token crosses the network in clear over `http://`. Use it over Tailscale or
behind a proxy that terminates TLS.

## Use the CLI from another machine

`--server` runs a `borrow-checker` command on the server's ledger. On a server
with [sign-in](#sign-in), sign the machine in first:

```console
laptop$ borrow-checker login https://finance.example.com
Open https://finance.example.com/activate and enter WDJB-MJHT
Signed in as alex. Expires after 30 days unused.
To use this server by default, add to /home/alex/.config/borrow-checker/config.toml:
  [remote]
  url = "https://finance.example.com"
laptop$ borrow-checker --server https://finance.example.com account list
```

Enter the code in any browser that is signed in to the server, as
[Sign in a computer](#sign-in-a-computer) describes. The browser can be on
another machine, so `login` also works over SSH. It needs `https://`, except to
a server on the same machine.

`login` does not change which ledger your commands use. To use the server for
every command, add the lines it prints to the config file. Without a URL,
`login` and `logout` take the server from `--server`, `BC_SERVER` or
`[remote] url`.

The token is in `$XDG_STATE_HOME/borrow-checker/credentials.toml`, or
`~/.local/state/borrow-checker/credentials.toml`, which only you may read. It is
not encrypted. It goes only to the server that issued it, matched by scheme,
host and port. Signing in again revokes the login token it replaces.

`borrow-checker logout` revokes the token and deletes it. If the server cannot
be reached, the token is still deleted, and may stay valid until it expires
or is revoked. `logout --everywhere` ends all your browser sessions, login tokens
and machine tokens.

### Tokens for jobs and for servers without sign-in

A job on a server with sign-in uses a [machine token](#machine-tokens). Set it
in `BC_TOKEN`, or store it once from a file:

```sh
borrow-checker login https://finance.example.com --with-token < token.txt
```

`logout` deletes a stored machine token and does not revoke it.

A server without sign-in has no `login`. Set the same token as `[server] token`
on the server, which then refuses any other, and give it to the CLI in
`BC_TOKEN` or the config file:

```toml
[remote]
url   = "http://100.64.0.10:7171"
token = "example-only-generate-your-own"
```

The CLI sends the first of these that it has: `BC_TOKEN`, `[remote] token`, the
stored token. No token has a flag, because other users of a machine can read the
arguments of a running command.

`--server` overrides `BC_SERVER`, which overrides `[remote] url`. An empty
value, as in `--server ""`, selects the local ledger.

A `[remote] token` goes only to the `[remote] url` in the same file. The scheme,
host and port must all match. When you choose another server, the CLI does not
send it. It sends the token stored for that server, or else none, and says so.
`BC_TOKEN` goes to whichever server you choose.

Install the same version on both machines. The server refuses a CLI of another
version.

A command prints the same output and exits with the same code as on the
server's own machine, with these differences:

- The server's config decides the display currency, the financial year, the
  fortnight anchor, the documents folder and the backup directory. "Today" is
  the date on the machine that runs the CLI, except in `report describe`
  and `report run`, where a report plugin gets the date on the server.
- A path in the output of `backup`, `import discard`, `sync` or `plugin list` is
  on the server.
- `restore <name>` stops the server, which applies the restore when it starts
  again.
- `backup --output`, `backup rekey`, `restore <path>`, `plugin install` and
  `plugin remove` work on local files, so they refuse a server. So does
  `--db-path`. `serve` refuses `--server` and ignores a configured server.
- An external subcommand gets `BC_SERVER` and `BC_TOKEN`, and no `BC_DB__PATH`.
  `BC_TOKEN` holds the token that the CLI would send, and is empty when there is
  none.

The CLI sends each request once and follows no redirect. It connects directly
and ignores proxy variables such as `HTTPS_PROXY`. When the connection is lost
during a change, the error says that the change may have been made. Check the
ledger before you run the command again. An interrupted `import upload` needs no
check. The server finishes a command whose client has gone.

## Statement uploads

`borrow-checker import upload` stores statements for an import profile. The next
import of that profile reads them:

```sh
export BC_SERVER=http://100.64.0.10:7171 BC_TOKEN=example-only-generate-your-own
borrow-checker import upload --profile 'Everyday account' june.csv july.csv
borrow-checker import run --profile 'Everyday account'
```

It prints what became of each file. A refused file does not stop the others, and
the command then exits 5. It stops when the connection or the token fails, and
lists the files it did not send. Running the same command again is safe.

An upload never replaces a file, so check new ones first:

```sh
borrow-checker import upload --dry-run --profile 'Everyday account' june.csv july.csv
```

It stores nothing. It prints whether each file would be accepted, and then what
an import would do with them and the files already there. The files travel in one
request, which grows them by a third, so together they may hold about 48 MiB.

To replace a stored file, remove it and upload the new one:

```sh
borrow-checker import files --profile 'Everyday account'
borrow-checker import remove --profile 'Everyday account' june.csv
```

This deletes the file on the server. It is refused while the ledger holds
postings that no other file accounts for. `import discard` the run that added
them first. After you edit the profile or rename one of its accounts, it can
also be refused for a file that was never imported.

A client other than the CLI sends the file as the body of
`PUT /uploads/{profile}/{filename}`. Percent-encode the profile name and the
file name:

```sh
curl --upload-file june.csv \
  http://100.64.0.10:7171/uploads/Everyday%20account/june.csv \
  -H "Authorization: Bearer $TOKEN" \
  -H "X-Contract-Hash: $(cat crates/bc-api/src/contract.sha256)"
```

Uploads need `documents-root` in the `[import]` config, and write access to it:

- The file goes to the directory the profile reads: `source_dir` for `csv`, the
  directory of `source_file` for the other importers. It is created inside the
  documents root if it is missing. A symlink that leads out of the root is
  refused, and so is one with an absolute target.
- The profile must read the name: `csv` matches it against `source_glob`, the
  others accept only the name in `source_file`. Any other name gets 422.
- Nothing is replaced. The same file again gets 200 with
  `"already_present": true`. A different file under a name in use gets 409.
- The filesystem must support hard links. On one that does not, every upload
  fails with 500.

When a bank exports the full history each time, set `files_overlap = true` in the
`csv` profile and upload each export under a new name that `source_glob` matches.
Rows that several files hold are then imported once. Each file must list every
row of the days it covers.

A column that you map to a metadata key after an import does not reach the rows
already imported. Add it with `--fill-metadata`, and look at the dry run first:

```sh
borrow-checker import run --profile 'Everyday account' --fill-metadata --dry-run
```

It adds the keys that a transaction lacks, and never changes or removes one. It
skips identical rows of one day that state different values, because their order
is all that tells them apart.

A profile that reads one file accepts a new version only after you move the old
one away. `import remove` does so once its imports are discarded.

A reverse proxy often has a lower body limit than the server. nginx allows 1 MiB
by default, so set `client_max_body_size 64m;` for the server's location. Caddy
has no limit by default.

A server killed during an upload can leave a `.bc-upload-*` directory beside the
statements. No import reads it. Delete it while no upload runs.

## Run under systemd

`~/.config/systemd/user/borrow-checker.service`:

```ini
[Unit]
Description=BorrowChecker web server
After=network-online.target

[Service]
ExecStart=%h/.local/bin/borrow-checker serve
Restart=always
RestartSec=2

[Install]
WantedBy=default.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now borrow-checker
loginctl enable-linger "$USER"   # keep it running when you log out
```

A restore from the web UI exits the server with status 75.
`Restart=always` restarts the server after any exit, status 75 included. The
new process swaps the backup in on startup.

A `borrow-checker` command run before the server is back swaps the backup in
itself, then runs on the restored ledger. While the old server is still
exiting, the command waits up to two seconds, then fails without reading or
writing the ledger. Run it again once the server is back.

If the swap fails, for example because the backup file has gone, the restore
is cancelled and the ledger is unchanged. The server logs the error and
starts. A CLI command fails with the error, and works when run again.

A restore from the web UI waits two seconds for a running CLI command, such as
a long import. If the command is still running, the page says so and nothing
is restored. Restore again once the command has finished.

The process that swaps the backup in first saves the replaced ledger as a
`pre-restore` backup, including anything written while the server was exiting.

The page waits for the server to answer, then reloads. Without a supervisor
such as systemd, a restore leaves the server stopped. Start it again to
apply the restore. After a minute the page says the server has not come
back; reload it once the server is running.

The web UI restores only from the open ledger's own pool,
`{backup-dir}/{ledger-id}/`, as of the server's startup. Another ledger's
backups and files at the root of the backup directory are refused. After you
change the backup directory in the web UI, restart the server before
restoring from the new directory.

## Run in a container

When a push to `main` passes CI and its image passes a smoke test, its last
commit is published as
`ghcr.io/jp-ellis/borrow-checker-server:<full commit hash>`. The `deploy`
branch points at the newest published commit. Only the newest 100 images are
kept.

The image holds `borrow-checker` and the first-party plugins, and runs
`borrow-checker serve` by default. It sets these variables:

| Variable | Value |
| --------------------------- | -------------------------------------- |
| `BORROW_CHECKER_PLUGIN_DIR` | `/usr/lib/borrow-checker/plugins` |
| `HOME` | `/var/lib/borrow-checker` |
| `XDG_DATA_HOME` | `/var/lib/borrow-checker/data` |
| `XDG_CONFIG_HOME` | `/var/lib/borrow-checker/config` |
| `BC_IMPORT__DOCUMENTS_ROOT` | `/var/lib/borrow-checker/documents` |

All state lives under `/var/lib/borrow-checker`. Mount a directory there that
the container's user can write. It holds:

- `data/borrow-checker/db.sqlite`, the ledger, with `backups/` beside it, and
  the [auth file](#the-auth-file) when sign-in is on
- `config/borrow-checker/config.toml`, the optional config file
- `documents/`, the files that imports read

The server listens on loopback unless told otherwise, so set `BC_SERVER__BIND`
in a container. Publish the port only to a reverse proxy. Turn on
[sign-in](#sign-in), or let the proxy supply it. If browsers reach the proxy by
name, list that name in `BC_SERVER__ALLOWED_HOSTS` (see
[Request checks](#request-checks)).

```sh
docker run --detach --name borrow-checker --restart always \
  --read-only --tmpfs /tmp \
  --user "$(id -u):$(id -g)" \
  --volume /srv/borrow-checker:/var/lib/borrow-checker \
  --env BC_SERVER__BIND=0.0.0.0:7171 \
  --env BC_SERVER__ALLOWED_HOSTS=ledger.example.com \
  --publish 127.0.0.1:7171:7171 \
  ghcr.io/jp-ellis/borrow-checker-server:<full commit hash>
```

A restart policy such as `--restart always` is what completes a restore from
the web UI.

## Roll back

**A version from before `[server.auth]` has no sign-in.** It does not
enforce the setting, and answers everybody who can reach its port. Before you
run one, put another barrier in front of it, such as sign-in at the reverse
proxy.

To roll back, run the older version: in a container, its commit hash. If the
newer version applied no database migration, no file needs restoring.

An upgrade applies all of its migrations or none of them. If the newer version
fails to start because a migration failed, the ledger is unchanged. The older
version starts without a restore.

The newer version may still have stored a kind of event or a value that the
older one does not know. A view that reads it then fails with an error. The
data is intact: go back to the newer version.

If the newer version did apply its migrations, the older version refuses to
start, saying a migration `was previously applied but is missing`. Restore the
backup taken before the upgrade by copying the file:

1. Stop the server.
1. Find `<timestamp>.pre-migration.sqlite` in the ledger's backup directory,
   `{backup-dir}/{ledger-id}/`. With the default config in a container, that
   is under `data/borrow-checker/backups/`. Take the first one written after
   you last ran the version you are returning to.
1. Move `db.sqlite`, `db.sqlite-wal` and `db.sqlite-shm` (those present) aside
   together, into a new, empty directory.
1. Copy the backup to where `db.sqlite` was.
1. Start the older version.

Edits made after the backup are lost.

The web UI and CLI of the older version cannot do this restore, because both
open the live database first. The web UI of the newer version cannot either:
the server migrates the restored database again as it restarts.

The backup is written unless `auto-pre-migration` is off in the `[backup]`
config. Each retry of a failed upgrade writes another one. Retention applies to
them (five per kind by default), so copy a backup elsewhere if you may need it
later.
