# orga.hobosec.space — VerseKit org server deployment

Real deployment of `crates/versekit-orgserver` on a bare Debian/Ubuntu VPS.
Static binary is built from this repo, served by systemd on `127.0.0.1:8080`, fronted by nginx with Let's Encrypt TLS.

## Files

| File | Installed as |
|---|---|
| `versekit-orgserver.service` | `/etc/systemd/system/versekit-orgserver.service` |
| `orga.hobosec.space.nginx` | `/etc/nginx/sites-available/orga.hobosec.space` (+ symlink in `sites-enabled/`) |
| `config.example.json` | `/etc/versekit-org/config.json` |

## Layout on the host

- binary: `/opt/versekit-orgserver/versekit-orgserver`
- config: `/etc/versekit-org/config.json` (root-owned, `0644`)
- state: `/var/lib/versekit-org/state.json` (owned by `versekit-org`)
- admin password: `/var/lib/versekit-org/admin-password.txt` (`0600`) or the `VERSEKIT_ORG_ADMIN_PASSWORD` env variable
- ACME webroot: `/var/www/orga-acme`

## Install

```bash
# 1. build (musl static, from the repo root)
cargo build --release -p versekit-orgserver --target x86_64-unknown-linux-musl

# 2. user + dirs
useradd --system --home /var/lib/versekit-org --shell /usr/sbin/nologin versekit-org
install -Dm755 target/x86_64-unknown-linux-musl/release/versekit-orgserver /opt/versekit-orgserver/versekit-orgserver
install -d -o versekit-org -g versekit-org -m750 /var/lib/versekit-org
install -d -m755 /etc/versekit-org /var/www/orga-acme
install -m644 config.example.json /etc/versekit-org/config.json

# 3. systemd
install -m644 versekit-orgserver.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now versekit-orgserver

# 4. nginx + cert
install -m644 orga.hobosec.space.nginx /etc/nginx/sites-available/orga.hobosec.space
ln -s ../sites-available/orga.hobosec.space /etc/nginx/sites-enabled/
certbot certonly --webroot -w /var/www/orga-acme -d orga.hobosec.space --non-interactive --agree-tos
nginx -t && systemctl reload nginx
```

## Notes

- **No IPv6 on the host**: do not add `listen [::]:80;` — nginx fails with
  `socket() [::]:80 failed (97: Address family not supported by protocol)`. Keep the
  server blocks IPv4-only.
- Health: `curl -s https://orga.hobosec.space/healthz` → `{"status":"ok"}`.
- Discovery: `https://orga.hobosec.space/.well-known/versekit-org.json`.
- Admin UI: `https://orga.hobosec.space/admin` (user `admin`, password from
  `/var/lib/versekit-org/admin-password.txt` or `versekit-orgserver --admin-password`).
- Members are edited in `config.json` → `members[]`, then `systemctl restart versekit-orgserver`.
  The admin UI is read-only for members.
- `name` / `tag` / `homepage` are branding; `public_url` must match the external HTTPS URL
  exactly, otherwise discovery and device-auth links point to the wrong place.
