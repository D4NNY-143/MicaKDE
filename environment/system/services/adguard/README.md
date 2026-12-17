# AdGuard Home — settings of this environment

AdGuard Home is not a pacman package; it lives in `/opt/AdGuardHome` and runs
as the systemd service `AdGuardHome.service`. Mica's Settings expect exactly
that path and the API on http://127.0.0.1:3000.

## Installation (once, with sudo)

```sh
curl -s -S -L https://raw.githubusercontent.com/AdguardTeam/AdGuardHome/master/scripts/install.sh | sudo sh -s -- -v
sudo systemctl enable --now AdGuardHome
```

Then open http://127.0.0.1:3000 and create the admin account.

## Credentials for Mica's Settings

The panel login is **not** shipped — it is personal. Enter user and password
once under *Privacy & security → AdGuard Home*; Mica stores them in
`~/.config/mica/mica.conf` (`adguard-user`, `adguard-password`).

## Settings used here

| Setting | Value |
| --- | --- |
| Upstream DNS | `tls://1.1.1.1`, `tls://1.0.0.1` (DNS-over-TLS, Cloudflare) |
| Bootstrap DNS | `9.9.9.10`, `149.112.112.10`, `2620:fe::10`, `2620:fe::fe:10` (Quad9) |
| Filters | AdGuard DNS filter, AdAway Default Blocklist (both enabled) |
| Protection | enabled |
| Safe Browsing / Parental | off |

Add the filters under *Filters → DNS blocklists*:

- `https://adguardteam.github.io/HostlistsRegistry/assets/filter_1.txt`
- `https://adguardteam.github.io/HostlistsRegistry/assets/filter_2.txt`

## Important: AdGuard must be the resolver

Mica assumes that AdGuard Home handles the machine's DNS resolution
(127.0.0.1:53). If `/etc/resolv.conf` or `resolvectl status` still points to
the router or DHCP server, AdGuard filters nothing. Then set the network's DNS
servers to `127.0.0.1` (NetworkManager:
`nmcli connection modify <name> ipv4.dns 127.0.0.1` and
`ipv4.ignore-auto-dns yes`) — check first that port 53 is free.
