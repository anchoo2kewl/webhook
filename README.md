# site-webhook

A small Rust program. GitHub sends a signed push event, and the program runs `git pull --ff-only origin main` in one folder.

It updates https://nayantara.biswas.me.

## Settings

Put these in `/etc/site-webhook.env` (owner root, mode 600). Never commit the secret.

| Name | Example |
|---|---|
| `WEBHOOK_SECRET` | the secret of the GitHub webhook |
| `WEBHOOK_PATH` | `/webhook/nayantara` |
| `SITE_DIR` | `/home/ubuntu/projects/nayantara-website` |
| `LISTEN` | `127.0.0.1:9876` |

## Build and install

```sh
cargo test
docker run --rm --platform linux/arm64 -v "$PWD":/w -w /w rust:alpine cargo build --release --target-dir target/linux
```

Copy `target/linux/release/site-webhook` to `/usr/local/bin/`, `systemd/site-webhook.service` to `/etc/systemd/system/` and `nginx/webhook.conf` to the nginx sites. Then run `systemctl enable --now site-webhook`.

- `ReadWritePaths` in the service file must be the same folder as `SITE_DIR`.
- Stop an older service on the same port first.
- The program does not read the event content: a signed event for a different branch only repeats the safe pull of `main`.
