# systemd units

```sh
sudo install -m 0755 target/release/ghost target/release/ghost-sandbox-exec target/release/ghost-sandbox-probe /usr/local/bin/
sudo install -m 0644 deploy/systemd/ghost.sysusers /etc/sysusers.d/ghost.conf
sudo systemd-sysusers
sudo install -m 0644 deploy/systemd/ghost-core.service /etc/systemd/system/
sudo -u ghost env GHOST_HOME=/var/lib/ghost ghost init
sudo systemctl enable --now ghost-core
sudo -u ghost ghost doctor
```

Install `ghost-gateway.service` the same way once the gateway binary is at
`/usr/local/bin/ghost-gateway`. Secrets such as `OPENAI_API_KEY` go in
`/etc/ghost/gateway.env` with mode 0600, owned by root.
