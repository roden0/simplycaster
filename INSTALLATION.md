# Installing SimplyCaster

Step-by-step instructions to put a SimplyCaster instance in production, written so an agent (an LLM with shell access to the server) can follow them end to end. People can follow them too. [README.md](README.md) is the reference for what each feature and setting does. This file is the procedure.

**Done means** all of these are true:

- `https://<DOMAIN>/` loads with a valid certificate.
- The Coordinator log says it listens, with STUN/TURN on and passkeys on.
- The human has signed in to `https://<DOMAIN>/backoffice` and registered a passkey.
- Two devices on different networks, one of them on mobile data, hear each other in a test Room.
- One backup snapshot exists.

Report each one to the human as checked, or as not checked and why.

## 0. Ask the human first

Some decisions belong to the human. Ask these before touching the server, and write the answers down:

1. **Domain** for the instance, e.g. `studio.example.com`. Its DNS A record must point to the server's public IPv4.
2. **Server access**: a Linux host with a public IPv4 address, sudo, and Docker Engine with the Compose plugin (or permission to install them).
3. **Reverse proxy**: is something already listening on ports 80/443 (Traefik, nginx, Coolify)? This picks the variant in step 3.
4. **Backups**: where off-site copies go (S3, Backblaze B2, a REST server, anything rclone reaches). The server's own disk is only acceptable for a trial.
5. **Email (optional)**: SMTP credentials and a sender on a domain verified with that provider. Without email, links are copied by hand, and everything else works.

Secrets (the backoffice token, the restic password) are generated on the server in step 4 and handed to the human. Never invent them, and never paste them into chats, issues or logs.

## 1. Check the server

Run these and fix anything that fails before going on:

```sh
docker --version && docker compose version              # Docker Engine and the Compose plugin
curl -4 -s https://ifconfig.me; echo                    # the public IPv4 → TURN_PUBLIC_IP
getent ahostsv4 <DOMAIN> | head -1                      # must print that same IPv4
sudo ss -ltnup | grep -E ':(80|443|3478)\b' || echo free # nothing else on these ports (unless variant B)
```

- If the DNS lookup prints another address, or nothing, stop. Ask the human to fix the A record and wait for it to propagate. Caddy cannot get a certificate without it, and browsers only record over HTTPS.
- **Firewall.** Open TCP 80 and 443, UDP 3478, and UDP 49160–49199. Do it in the host firewall (`ufw`, `iptables`, `nftables`) **and** in the provider's cloud firewall or security group, if it has one. That second layer is the usual reason the live conversation fails while the web page works. The UDP ports carry the live conversation and the cameras. Without them, Participants still record their Tracks, but they cannot hear each other.

## 2. Get the files

```sh
mkdir -p ~/simplycaster && cd ~/simplycaster
curl -fsSLO https://raw.githubusercontent.com/roden0/simplycaster/main/docker-compose.yml
curl -fsSL https://raw.githubusercontent.com/roden0/simplycaster/main/.env.example -o .env
chmod 600 .env
```

Check which image `docker-compose.yml` uses (`grep image: docker-compose.yml`). It must be a pinned version (`ghcr.io/roden0/simplycaster:X.Y.Z`), ideally the latest on the [releases page](https://github.com/roden0/simplycaster/releases). Never use `latest`.

## 3. Choose the variant

- **A. Nothing else on 80/443 (default).** Keep the compose file as it is. The `caddy` service gets the certificate and proxies to the Coordinator.
- **B. An existing reverse proxy.** Remove the `caddy` service. Under `simplycaster`, add `ports: ["127.0.0.1:3000:3000"]` next to the UDP ports, and point the proxy at `http://127.0.0.1:3000`. The proxy must meet all of these, and each one breaks something specific when missing:
  - **WebSockets pass through.** The Room uses `/ws`.
  - **Uploads up to 500 MB are allowed.** Podcast Episodes are large, e.g. `client_max_body_size 500m;` in nginx.
  - **Responses are not compressed.** Compression breaks byte ranges, which Apple Podcasts needs. In Coolify, turn off *Enable Gzip Compression*.
  - **`X-Forwarded-For` is sent.** Otherwise the rate limit sees every listener as the proxy.
- **C. Coolify (or any platform without this compose file).** Deploy the image `ghcr.io/roden0/simplycaster:X.Y.Z` with:
  - a persistent volume on `/data`;
  - the variables from step 4;
  - the UDP ports mapped with **the same numbers** outside and inside.

  Coolify does not back up volumes, so in step 7 use the host script in [`deploy/host-backup/`](deploy/host-backup/) instead of the `backup` service.

## 4. Fill in `.env`

Generate the secrets on the server:

```sh
openssl rand -hex 16   # BACKOFFICE_TOKEN (32 characters; the Coordinator refuses fewer)
openssl rand -hex 24   # RESTIC_PASSWORD
```

Then edit `.env`. Every variable is explained in the file itself. The ones that matter:

| Variable | Value | Gotcha |
|---|---|---|
| `DOMAIN` | the domain from step 0 | Without a scheme: `studio.example.com`. Compose builds `PUBLIC_URL=https://<DOMAIN>` from it. |
| `BACKOFFICE_TOKEN` | generated above | Signs in as the Initial Admin. It stops working once the human deletes that Admin (step 6). |
| `TURN_PUBLIC_IP` | the IPv4 from step 1 | An IP address, never the domain. Empty turns TURN off, and then only direct connections work. That is fine on a LAN but fails for 10–25 % of real networks (mobile CGNAT, offices). |
| `RESTIC_PASSWORD` | generated above | Without it the backups cannot be restored. |
| `RESTIC_REPOSITORY` and its credentials | from step 0 | Left as `/backups`, they go to `./backups` on this same server. |
| `SMTP_URL`, `SMTP_FROM` | optional | `smtps://user:pass@host:465`. URL-encode special characters in the user and password. |

Leave `TURN_PORT` and `TURN_RELAY_PORTS` at their defaults unless those ports are taken. If you change them, change the firewall to match.

**Give the human `BACKOFFICE_TOKEN` and `RESTIC_PASSWORD` now.** Hand them over directly, and ask them to keep the restic password somewhere other than this server.

## 5. Start and verify

```sh
docker compose pull && docker compose up -d
docker compose ps                         # all services "running", none restarting
docker compose logs simplycaster | tail   # see below
curl -sSI https://<DOMAIN>/ | head -1      # HTTP/2 200 (Caddy may take a minute for the certificate)
```

The Coordinator log must show these lines:

- `Coordinator listening on http://0.0.0.0:3000…`
- `live conversation: STUN/TURN on udp <TURN_PUBLIC_IP>:3478`. If it says `no STUN/TURN`, `TURN_PUBLIC_IP` is empty.
- No `passkeys: off` line. That line means `PUBLIC_URL` is missing or invalid.

If the container keeps restarting, the last log line says why. The usual causes:

- `BACKOFFICE_TOKEN` is shorter than 32 characters.
- `TURN_PUBLIC_IP` is not an IP address.
- A port is already in use.
- `data/session.key` is empty. Deleting that file creates a new one and signs everyone out.

## 6. First sign-in (the human, in a browser)

Passkeys need a person and a browser, so hand over here and check back. The human should:

1. Open `https://<DOMAIN>/backoffice` and sign in with `BACKOFFICE_TOKEN`.
2. In **Accounts**, create an Admin Account for themselves and open its enrolment link to register a passkey.
3. Sign out, and sign in again with the passkey.
4. Only once the passkey works, delete the **Initial Admin**. From then on the token no longer signs in.

If no Admin can sign in any more, remove the Admins from `data/accounts.json` and restart. The Initial Admin comes back.

## 7. Test a Room and the backups

**Live conversation.** In **Rooms**, create a test Room and invite one Guest. Open the two links on two devices on **different networks**, one on mobile data, both with headphones. Each card must show `live: you hear each other`. Record a short Take and check its Tracks appear in the backoffice.

- If the page works but the live conversation does not connect, the UDP ports are blocked (step 1).
- While a test runs, nobody else should open those links: opening a Participant link takes the connection from whoever has it.

**Backups.** The `backup` service snapshots `./data` at start and then daily:

```sh
docker compose run --rm --entrypoint restic backup snapshots   # at least one snapshot
```

For variant C, or for a host-level timer, follow [`deploy/host-backup/`](deploy/host-backup/). It has a script, a systemd timer and an env file, and it can send an optional Telegram alert when a backup fails. Back up the whole `./data` folder. It holds the Rooms, `accounts.json`, `session.key`, `email.key` (without it, Account emails must be typed again) and the Podcasts.

## Notes for operating it

- **Upgrading:** read the release notes first, change the image tag in `docker-compose.yml`, then run `docker compose pull && docker compose up -d`. Ask everyone in an open Room to reload their page, because until they do, their browser runs the old client. More in [README.md](README.md#upgrading).
- **`PUBLIC_URL` is part of every passkey.** Changing the domain means everyone registers their passkeys again.
- **Disk:** Tracks and Podcast audio fill `./data` without warning, and FLAC conversions take much more than the Ogg originals. The Dashboard shows free space.
- **Local trial without a domain:** run `make run` from a clone of the repository. It serves `http://localhost:3000`, signs in with `admin`, and has no TURN. See [CONTRIBUTING.md](CONTRIBUTING.md).
