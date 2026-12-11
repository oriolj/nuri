# USER_TODO — waiting on Oriol

Things only Oriol can do: they need his sudo password or are his decisions. Remove an item once it
is done; `git log` keeps the history.

- [ ] **Decide the base**: should nuri follow `upstream/main` or release tags such as `v26.04` (the
  installed package)? See [CLAUDE.md](CLAUDE.md) § Open decisions. *Why you:* it decides how often
  and how painfully we rebase. *Blocked until done:* nothing yet. `master` follows `upstream/main`
  meanwhile.
- [ ] **GitHub remote**: create `oriolj/nuri` (public or private) or keep the fork local only.
  *Why you:* publishing is your call. *Blocked until done:* a backup of the patch stack off this
  machine (the `/home` snapshots cover it locally).
- [ ] **Bring the X13 (`x13gen3`, LAN `192.168.7.121`) up to date for real-hardware tests**
  (paused 2026-12-11: the first update attempt went wrong; testing continues in the VM only). It was
  3 months behind (1,238 updates, noctalia v4, June dotfiles, Tailscale logged out). In order:
  `ssh -t oriol@192.168.7.121 'sudo pacman -Syu'`, reboot it, then from minisforum
  `cd ~/Syncthing/Syncthing-mobile-docs/hq/homelab/ansible && ansible-playbook playbooks/site.yml -e target=x13gen3 -e ansible_host=192.168.7.121`
  (noctalia v5, dotfiles, greetd), and `sudo tailscale up` on it to rejoin the tailnet.
  *Why you:* every step needs its sudo password (and the Tailscale login). *Blocked until done:*
  installing nuri there and testing gestures, HiDPI, suspend and smoothness on real hardware.
